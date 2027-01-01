# Native shared memory and bounded motion event queues

## Shared memory

ASharedMemory creates an app-owned anonymous region. Rust owns the
returned Unix descriptor, can make an explicitly synchronized mmap
view, and unmaps with a guard. Checked offset/length access prevents
overflow and out-of-bounds views. Writable bytes are either initialized
by the app or represented as MaybeUninit. No executable mappings,
arbitrary pointers, other-process memory or automatic IPC export.
Borrowed descriptor is the extension seam for app-controlled zero-copy
IPC; any external sharing requires explicit synchronization.
Read-only attenuation uses Android's setProt for future mappings; it
does not claim to revoke existing exported mappings.

[NDK shared memory](https://developer.android.com/ndk/reference/group/memory)
and [Android SharedMemory contract](https://developer.android.com/reference/android/os/SharedMemory)
define the fd and protection model. NDK C prototypes, mmap flags and
platform offset width are verified across all four supported ABIs.
The Android fixture writes fixed synthetic bytes to an app-created
region, unmaps, restricts future write access and checks a new read
mapping; no external process is involved.

## Motion sensor data path

The app's own package token is derived from its Context. On a dedicated
native Looper, ASensorManager creates a bounded app queue, no Java event
bridge or system-wide sensor observation. Explicit app foreground
motion feature chooses accelerometer or gyroscope, with normal capped
sampling rate and hardware minimum interval. No background listener,
location, body sensor, identifiers or ongoing collection. The caller
disables and closes when the feature ends. Native callback ident is
unique to the owner loop; stale events cannot be reinterpreted as a
new queue. Native reads batch up to 32 events into stack storage,
using only initialized documented components of the C union, and write
typed accelerometer / gyro vectors into caller-provided storage.
Unknown or unexpected types are skipped. Timestamps use Android's
sensor monotonic domain.

[NDK sensor reference](https://developer.android.com/ndk/reference/group/sensor)
and [Android motion sensor guide](https://developer.android.com/develop/sensors-and-location/sensors/sensors_motion)
define fields, units, sensor queue lifecycle and rate constraints.
NDK checks verify the entire used struct layout and prototypes across
four ABIs. Host tests verify the accepted motion sensor types.
Only an explicitly flagged disposable **virtual emulator** runs the
native acceleration queue test, with an emulator check in the sample.
No real physical motion samples are taken or logged by the ordinary
smoke launcher.

## Explicit motion batching timing

The app can query public minimum-period and FIFO capacity metadata for the
selected motion sensor without enabling it. `enable_with_timing` sends the
checked period and maximum delivery delay directly to
[ASensorEventQueue_registerSensor](https://developer.android.com/ndk/reference/group/sensor).
The [AOSP registration implementation](https://android.googlesource.com/platform/frameworks/base/+/oreo-release/native/android/sensor.cpp)
passes both parameters to the sensor event queue. The normal 200 Hz cap remains, and 0 delay is the streaming default. FIFO
capacity is advisory; Android or an emulator may deliver without batching.
The fixture checks the request path and ordinary virtual samples, not actual
hardware FIFO timing or power savings. No automatic sampling is scheduled.


### Read-only snapshot publication

For a completed app-local dataset, `SharedSnapshot::try_generate` writes
bounded chunks into a single temporary NDK shared-memory mapping. An append
beyond capacity leaves the initialized prefix unchanged. A generator error
returns no snapshot. On success the writer is unmapped first; the same region is
then restricted to read-only with `ASharedMemory_setProt`. The descriptor stays
private so no mapping can have been exported before this transition.

`SharedSnapshot::read` maps the initialized prefix for each reader without
copying the dataset into a Rust heap buffer. The view may not outlive its
mapping or owner; readers can map independently from different Rust threads.
Only data available before construction returns is visible; there is no
incremental update, external descriptor import, or interprocess publishing
protocol. Android's protection change does not affect existing mappings; that
is why the writer is unmapped before protection and why the raw descriptor is
not exposed. See the [NDK shared memory contract](https://developer.android.com/ndk/reference/group/memory).

A worker can use `SharedSnapshotWriter::append_read(reader, max_bytes)`
to read once directly into that same final mapping, avoiding an intermediate
Rust buffer. One generic read offers and zeros at most 16 KiB before handing it to a safe
[`Read` implementation](https://doc.rust-lang.org/std/io/trait.Read.html#tymethod.read).
A short read advances only by the returned count; EOF advances by zero.
An error or impossible length leaves the initialized prefix intact, but
does not roll back external source side effects. The next attempt clears
its own offered span again. The caller chooses its blocking and retry
policy. This is the same app-private read-only publication path, not a
Linux strictly sealed allocation or a measured performance claim.

If the source is a live app-owned descriptor, `append_fd_read` instead
uses [the native read contract](https://man7.org/linux/man-pages/man2/read.2.html)
directly against the checked writable span. It does not pre-zero that
span. Only a successful byte count becomes visible, no more than the
caller requested. This is not a speed benchmark or a claim about what the
kernel copies internally.

### App Java shared-memory handoff

`Env::duplicate_app_shared_memory` checks the app-supplied Java object,
copies its descriptor through the public Android JNI ABI, bounds the
reported native size, and publishes an independent close-on-exec owner.
The app must coordinate source close and not launch another process
during the call: the Android NDK can return a temporary non-CLOEXEC
descriptor. The Rust API does not expose that descriptor or alter the
original allocation. A read-only Rust mapping still requires the app
to synchronize every foreign writer and initialized byte range.

References: [NDK shared memory](https://developer.android.com/ndk/reference/group/memory)
and [pinned AOSP duplication implementation](https://android.googlesource.com/platform/frameworks/base/+/a61f94ef827bfbaad7c76e8a297bf8d9ecf290be/native/android/sharedmem.cpp).
A disposable ART probe creates and seals its own memory, exercises
wrong type and size rejection, reads the exact first bytes in Rust, then
confirms the original Java memory can still be read after the Rust
duplicate closes. No external data, processes, or writable shared reads.


### Immutable data across app-owned descriptor handoff

`SealedAppMemory` writes initialized bytes into an anonymous API 30
memfd explicitly created with MFD_NOEXEC_SEAL, then installs WRITE, GROW,
SHRINK and SEAL together before
exposing a descriptor. A receiver independently checks the full kernel
seals, non-executable mode and a size cap before mapping read-only. Denial of future writes
alone is insufficient: a pre-existing writable shared map would prevent
the required full WRITE seal. Plain ASharedMemory is intentionally not a
fallback for this contract.

Compare [Linux memfd file sealing](https://man7.org/linux/man-pages/man2/memfd_create.2.html)
and [AOSP's ashmem compatibility layer](https://android.googlesource.com/platform/system/core/+/android16-release/libcutils/ashmem-dev.cpp),
which can use a future-write seal for a different mapping contract.
The fixture checks write/grow/shrink denial, independent receiver limits,
and native mapping on an app-owned local Binder transaction. This does
not expose a peer service or map executable memory.


`SealedAppMemory::try_generate` exposes fresh zeroed writable pages only
inside a caller closure. No Rust staging buffer or descriptor is exposed.
The bridge unmaps that writer, discards bytes outside the declared prefix,
then seals and verifies the exact size before returning a read-only owner.
An error, oversize return or unwind drops the staging region. The native
fixture generates into a larger region, confirms only the declared prefix
survives, and passes the sealed descriptor through the same private Binder.


The receiver also requires `FD_CLOEXEC` on its own descriptor. It rejects
an inheritable handoff even if the payload is fully sealed, rather than
setting the flag after receipt and implying that the descriptor was
non-inheritable all along. A fresh native create and the app's local
handoff use independently owned non-inheritable descriptors.

Linux kernels and Android application policies may require explicit
non-executable memfd creation. LutinRS always requests `MFD_NOEXEC_SEAL`
and checks `F_SEAL_EXEC` and non-executable mode on adoption. It neither
retries with executable-capable flags nor changes platform policy. Kernels
older than Linux 6.3 lack `MFD_NOEXEC_SEAL` and return `io::ErrorKind::Unsupported`
carrying `native::StrictMemfdUnavailable`; detect it with
`StrictMemfdUnavailable::find(&error)` (it is never an invalid-argument error). Use
`SealedAppMemory::probe_support()` when the feature is optional. It checks
creation and every required seal on an empty private descriptor. A missing
libc entry point or unsupported creation flags can be reported separately
from policy, resource and verification errors, which are not suppressed.
Use the independent `SharedMemory` API for its explicitly synchronized
mapping contract, not as a substitute for sealed descriptor handoff. See
[AOSP Android 15's memfd allocation](https://android.googlesource.com/platform/system/core/+/refs/tags/android-15.0.0_r36/libcutils/ashmem-dev.cpp)
and [Android kernel memfd policy](https://android.googlesource.com/kernel/common/+/refs/tags/android15-6.6-2025-04_r2/mm/memfd.c).


Reader mappings are private and use PROT_READ, while writable staging
uses MAP_SHARED only before the descriptor is sealed or exposed.
This avoids requesting shared-write eligibility on kernels that
reject even a read-only shared map from a write-capable descriptor
after sealing. It never changes the file seals or Android policy.
See the [Android kernel memfd mapping checks](https://android.googlesource.com/kernel/common/+/refs/heads/android-mainline/mm/memfd.c).

`map_range` uses the real Bionic page size and aligns down only the
native mapping base. The borrowed Rust slice is exactly the requested
initialized subrange; rounded mapping bytes cannot leak into the view.
This can avoid mapping a whole large anonymous file for a small range.
See the [Bionic page-size implementation](https://android.googlesource.com/platform/bionic/+/249a7ae70e3e051d55696d5028f2c3600ab6a6f0/libc/bionic/getpagesize.cpp).
Linux tests cover crossing a real page boundary, and the Android fixture
checks a nonzero-offset range, empty end and overrun rejection.

### Positional scatter reads from one stored APK asset

`AssetRegion::read_vectored_at` uses Bionic `preadv64` for a direct
read into up to sixteen nonempty caller destinations. It shares the
validated one-asset descriptor extent, trims the final vector before the
kernel call, leaves any other APK entry inaccessible, and does not move
the sequential position. The `Read` adapter advances its own cursor by
only the bytes actually returned. This is blocking file I/O, not an
audio-callback operation. No containing APK descriptor is exposed.

See the [Bionic positional 64-bit scatter contract](https://android.googlesource.com/platform/bionic/+/756e765fa408c6aedb1f6cbe95645ffed6874909/libc/include/sys/uio.h).
The local test covers a sparse >4 GiB offset; the Android fixture uses
only the app's bundled stored asset and checks its exact tail, untouched
caller suffix, and unchanged cursor.

### Atomic first-writer-wins publication in app-private storage

`AtomicFile::commit_if_absent` flushes the private staged file and
uses directory-relative `renameat2(RENAME_NOREPLACE)` on Android API
30+. An existing name, including a dangling symlink, is never replaced.
An unavailable API or failing filesystem is reported without an
existence-check fallback, which would be racy. Directory sync remains a
separate post-publication outcome; if it fails, do not treat the new name
as rolled back. Use the ordinary `commit` only when replacement is wanted.

See [Bionic's public API](https://android.googlesource.com/platform/bionic/+/73ed0c4525121d5ba7c0326f348e780935e6f7cc/libc/include/stdio.h)
and [the Linux kernel's atomic name check](https://android.googlesource.com/kernel/common/+/refs/heads/android15-6.6-2025-10/fs/namei.c).
The host fixture races two independent stages and tests a symlink; the
Android fixture uses only a disposable app-private cache directory.

A dedicated `NativeDirectoryWatch::read_target_batch` filters one exact
entry within the caller-owned watched directory. It reports the union of
matching event flags and keeps overflow or watch invalidation even if no
names match. Unrelated stage names are consumed but not treated as a
target change. An event is a refresh signal, not evidence the file still
exists, and the API performs no scan. See the
[Android common kernel inotify UAPI](https://android.googlesource.com/kernel/common/+/refs/heads/android-mainline/include/uapi/linux/inotify.h).
The Android fixture checks that successful atomic publication produces
a destination event and rejected publication removes only its temporary
stage without invalidating the published name.

`open_published_app_file` gives a read-only, generation-stable inode
from the same app-owned directory. It validates a single relative name,
takes a no-follow path descriptor, accepts only a regular inode, and
reopens that held process descriptor instead of re-resolving the mutable
name. The normal read permission check still applies. It then confirms
device/inode identity. Symbolic links and nonregular entries are refused
before a content open. A later atomic rename does not replace the already
open descriptor; in-place writes are not made immutable.

See [Android's open flag handling](https://android.googlesource.com/kernel/common/+/refs/heads/android15-6.6-lts/fs/open.c)
and [Linux procfs descriptor semantics](https://docs.kernel.org/filesystems/proc.html).
The ABI check accounts for different ARM and x86 `O_NOFOLLOW` bits.
The fixtures exercise a replacement and reject an app-local symlink.

### Reserve capacity before publishing an app file

`AtomicFile::reserve_range` invokes native Bionic/Linux
`fallocate64(FALLOC_FL_KEEP_SIZE)` on the unpublished inode. It reports
unsupported allocation and storage errors; it does not pad the file,
move the cursor, or expose a partial publication. Use it on an app-owned
worker with a bounded expected file size for an atomic download or export.
It does not promise space for all future metadata or other files, and
reserve success is separate from durable sync and publication.

See the [Bionic Android 15 signature](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/fcntl.h),
[Linux v6.12 allocation checks](https://github.com/torvalds/linux/blob/v6.12/fs/open.c)
and [the KEEP_SIZE contract](https://man7.org/linux/man-pages/man2/fallocate.2.html).
The host and Android fixtures use a bounded 8 KiB reservation on a
disposable app file and check overflow, original visibility and exact
final bytes. This is not a storage throughput measurement.

`AtomicFile::try_stage_pipe` feeds a caller-owned anonymous
`PipeReader` into the unpublished inode using native Linux/Bionic
`splice`. Only one bounded transfer is attempted. Empty-but-open,
positive partial progress, and drained-and-closed are separate outcomes.
The pipe read does not wait for data, but the file write may block;
run it on a worker. It removes the Rust payload buffer, not necessarily
all internal kernel copies. The ordinary explicit commit and cleanup
rules still apply.

References: [Bionic Android 15 splice ABI](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/fcntl.h),
[Linux v6.12 splice implementation](https://github.com/torvalds/linux/blob/v6.12/fs/splice.c)
and [Linux splice(2) blocking behavior](https://man7.org/linux/man-pages/man2/splice.2.html).
The fixtures use a disposable private pipe and cache staging file only,
and check the exact final bytes and unchanged pre-publication destination.

The runnable integration also registers an owned poll-only alias of its
pipe read end with its private native Looper. An input event is a hint
to try transfer. Hangup is not proof that no bytes remain: only the
actual pipe transfer can distinguish a final data prefix from EOF.
The integration closes the producer with seven real fixture bytes still
queued, drains them, and unregisters the poll alias before publishing.
See the [public Looper event flags](https://developer.android.com/ndk/reference/group/looper)
and [Android 15 Looper epoll translation](https://github.com/aosp-mirror/platform_system_core/blob/android-15.0.0_r1/libutils/Looper.cpp).


### App-owned stable advisory lease

`try_app_file_lease` is a nonwaiting exclusive Linux/Bionic `flock` on
a dedicated lock name in an app-owned local directory. Calls open separate
file descriptions; the Rust guard owns one and never exposes or duplicates
its descriptor. Contention returns `None`. Dropping the guard explicitly unlocks the file before closing its descriptor,
without deleting the anchor. The explicit unlock also avoids holding the
lease during a brief close-on-exec inheritance window. All callers must agree to leave the lock
inode in place; lock the separate stable inode, not the data file that the
app replaces atomically. This is cooperative synchronization, not access
control or network filesystem locking.

See [flock(2) open-file-description semantics](https://man7.org/linux/man-pages/man2/flock.2.html),
[Linux v6.12 lock implementation](https://github.com/torvalds/linux/blob/v6.12/fs/locks.c)
and [Bionic Android 15 declarations](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/sys/file.h).
The Android fixture uses separate open descriptions in one app process,
then reopens after releasing the first holder and verifies the anchor inode
is unchanged. A separate Linux fixture starts another process, verifies
contention and confirms release when that process exits with its lease
still alive. Separate Android processes have not been tested.

### Volume budget from an open app descriptor

`AppFileVolume::for_file` reads Bionic `fstatvfs` directly on an
already-open regular file or directory. It avoids reopening any path.
Byte totals multiply native block counts by the accounting fragment
size, not the I/O block size. Reserved space and the mount's read-only
flag are kept separate from app quota and access decisions. Neither the
partition identity nor file contents are exposed. A snapshot may change
before allocation; actual reservation is the source of truth.

See [Bionic Android 15 struct and prototype](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/sys/statvfs.h),
[Bionic conversion code](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/bionic/statvfs.cpp)
and [statvfs(3) block accounting](https://man7.org/linux/man-pages/man3/statvfs.3.html).
C validation compares offsets and widths across the four Android ABIs.
On Bionic 32-bit, block counters are native 32-bit fields even in the
suffixed statvfs64 structure; this interface does not invent missing bits.
The Linux fixture verifies the same open file after a rename; the API 35
fixture compares an open app cache directory and its file descriptor.

`AtomicFile::begin_with(.., StageSource::ReservedRange { .. }, None)` composes capacity reservation
and the existing native direct range copy before an explicit commit.
It validates source bounds before creating the unpublished stage, reserves
only the required nonempty output, and then copies through Bionic
`sendfile64` with a separate input offset. A failure drops the stage; the
source cursor and published name remain untouched. Zero-length ranges do
not attempt native reservation. A volume snapshot is informational and
does not replace attempting the actual reservation.

See [Bionic Android 15 sendfile ABI](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/sys/sendfile.h)
and [Linux sendfile(2) explicit offset semantics](https://man7.org/linux/man-pages/man2/sendfile.2.html).
The fixtures assert exact file contents and unchanged cursor without
trying to exhaust app or system storage.


### Transfer an app-private batch in one message

`app_fd_batch_channel` sends one through eight already-owned descriptors
as a single nonblocking Unix `SOCK_SEQPACKET` record. It uses one counted
`SCM_RIGHTS` payload and keeps sender order. The unnamed pair has no peer
discovery or public address. It duplicates capabilities without copying
their file contents or consuming the originals. Status and offsets may
remain shared through the underlying open-file descriptions. A rejected
or truncated record exposes no partial batch: the kernel closes excess
rights and Rust closes every installed descriptor it received. The
kernel applies close-on-exec during receipt. Use the duplicate poll FD
only for readiness; keep the batch receiver as the sole reader.

Unlike eight independent sends, the receiver sees one complete record
or none. This is a message-count reduction, not a measured throughput
or cross-process security claim. The worker fixture queues two app-owned
socket endpoints, closes the sender, observes NDK Looper readiness,
checks both byte labels in order, and only then sees channel closure.

References: [Linux SCM_RIGHTS contract, man-pages 6.13](https://kernel.googlesource.com/pub/scm/docs/man-pages/man-pages/+/refs/tags/man-pages-6.13/man/man7/unix.7),
[recvmsg and MSG_CMSG_CLOEXEC](https://www.man7.org/linux/man-pages/man2/recvmsg.2.html)
and [nix 0.29 sendmsg/cmsg implementation](https://fuchsia.googlesource.com/fuchsia/+/9619ca99dd1cc5ada4ca8b1cf0f857939e50feb4/third_party/rust_crates/vendor/nix-0.29.0/src/sys/socket/mod.rs).

A worker may use `AppFdBatchReceiver::receive_cancellable` with a dedicated
`NativeEventCounter`. One `poll` observes the channel and eventfd. If both
are readable in the same observation, cancellation wins and leaves the
batch queued. The caller may acknowledge cancellation by draining the
counter; receipt itself does not clear it. A later notification cannot
recall a receive already admitted by poll. Timeout, peer closure, and
cancellation remain distinct and the existing monotonic deadline is not
extended by an interrupted poll.

Sources: [poll(2)](https://man7.org/linux/man-pages/man2/poll.2.html),
[eventfd(2)](https://man7.org/linux/man-pages/man2/eventfd.2.html),
and [AOSP Android 15 Looper's eventfd wake](https://github.com/aosp-mirror/platform_system_core/blob/android-15.0.0_r1/libutils/Looper.cpp#L410-L429).

### Cancel a pipe wait before the next private file chunk

`AtomicFile::stage_pipe_cancellable` waits for one bounded native
pipe-to-stage splice or an app-owned event counter. Cancellation wins if
both FDs are ready in the same poll. It consumes neither queued pipe
bytes nor the event counter, leaves the staged prefix private, and does
not publish or roll back the stage. After clearing the event, the same
pipe and stage can continue. The timeout only bounds readiness waiting:
once admitted, a filesystem write may block and cannot be recalled.
Use a worker thread and an app-owned pipe, not the UI or audio callback.

Sources: [Linux v6.12 splice implementation](https://github.com/torvalds/linux/blob/v6.12/fs/splice.c),
[splice(2) nonblocking scope](https://man7.org/linux/man-pages/man2/splice.2.html)
and [Bionic Android 15 fcntl declarations](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/fcntl.h).

### Observe the backlog of a private pipe

`PipeOccupancy` reads native `F_GETPIPE_SZ` and `FIONREAD` on either
typed endpoint of an app-owned pipe without consuming bytes, changing
flags, or resizing it. The output distinguishes kernel capacity from
queued unread bytes. They are two observations, not an atomic result.
Even at a constant capacity, their difference is not a guarantee that
the next write fits: buffering granularity and other owners can affect
progress. The caller still honors readiness and the actual write result.

The Android fixture reads both endpoints of an unnamed disposable pipe,
checks the unread count before and after one partial read, and verifies
the original bytes remain unchanged after observation. It does not read
or alter process-wide limits.

Sources: [Linux pipe capacity and unread counts](https://man7.org/linux/man-pages/man7/pipe.7.html)
and [Linux v6.12 pipe implementation](https://github.com/torvalds/linux/blob/v6.12/fs/pipe.c).

### Request capacity for one app-owned pipe

`request_pipe_capacity` is an opt-in native `F_SETPIPE_SZ` on the owned
writer. It accepts positive requests of at most one MiB and returns the
kernel-selected rounded capacity. The limit is on the request, not a
claim about a device's actual pipe geometry. Both endpoints see the
result; it neither consumes nor writes data. A kernel refusal is
reported directly, including a busy shrink or a system quota. The
helper does not change any global limit or retry with a different size.

Host and Android fixtures request the smallest capacity on a disposable
pipe with an already queued record. The test accepts either a smaller
size or the existing minimum, checks the returned capacity against an
independent read, and verifies the original payload. See
[Linux F_SETPIPE_SZ rounding and refusal](https://man7.org/linux/man-pages/man2/F_GETPIPE_SZ.2const.html).


### Data ranges of a published app-private sparse file

`PublishedSparseFile::open(directory, name)` keeps a separately opened
regular-file descriptor, with no caller cursor to disturb. Use immutable
generations and publish replacements atomically; an open descriptor retains
the old inode, not an immutable snapshot of in-place writes. Each
`next_data_range(offset)` makes at most one `SEEK_DATA` and one `SEEK_HOLE`
query and returns a half-open logical range, end of data, or unsupported.
Resume from the returned end. Unsupported is not end of file: process the
bytes normally. A filesystem may conservatively classify holes as data,
so do not use these results as physical allocation or savings estimates.
The extent query does not read, rewrite, or pad contents. To consume the
range without a path lookup race, call positional `read_at` on the same
object; it reads the original inode and does not move either cursor.

The direct ABI follows [Bionic Android 15 `lseek64`](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/unistd.h)
and [Linux `lseek(2)`](https://man7.org/linux/man-pages/man2/lseek.2.html).
[Linux ext4 v6.12](https://github.com/torvalds/linux/blob/v6.12/fs/ext4/file.c)
illustrates why exact reported boundaries are filesystem-specific. The
host fixture exercises a sparse offset above 4 GiB. The Android fixture
uses a disposable cache file with leading and trailing holes, and checks
the original range and a separate reader after an atomic replacement.


### Clear a range in an unpublished app file

`AtomicFile::clear_staged_range` uses `fallocate64(PUNCH_HOLE | KEEP_SIZE)`
only on the new stage. It rejects empty, overflowing and past-EOF ranges.
Success reads as zero everywhere inside the range, leaves adjacent bytes,
size and cursor unchanged, and may free whole covered blocks. It does not
modify the previous publication and does not make the staged file visible.
No zero-write fallback is attempted when the filesystem refuses. If clearing
is required and the request fails, discard the stage before publication.

See [Bionic Android 15 `fallocate64`](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/fcntl.h),
[Linux 6.12 fallocate flags](https://github.com/torvalds/linux/blob/v6.12/include/uapi/linux/falloc.h)
and [Linux hole-punching contract](https://man7.org/linux/man-pages/man2/fallocate.2.html).
The Android fixture verifies unaligned edges, old publication visibility and
post-clear append position; it does not estimate bytes reclaimed.


### Copy a sparse generation into an unpublished stage

`AtomicFile::begin_with(.., StageSource::SparseGeneration { .. }, None)` threads a caller-owned,
immutable generation's logical extents into a fresh stage using
[`sendfile64`](https://github.com/aosp-mirror/platform_bionic/blob/android-15.0.0_r1/libc/include/sys/sendfile.h).
It writes only ranges the source filesystem says contain data, keeps the
source's logical length (including a trailing hole), and positions the
stage for appends. Separate logical-byte and extent-count limits bound
accepted work. A native refusal or budget failure drops the whole stage,
leaving the previous publication visible. Only an explicit commit
publishes the completed copy. This does not promise that the filesystem
represents every zero range as a hole or preserves exact physical layout.

See [Linux extent rules](https://man7.org/linux/man-pages/man2/lseek.2.html)
and [explicit input-offset copy](https://man7.org/linux/man-pages/man2/sendfile.2.html).
The local and Android fixtures use disposable files with disjoint data,
check old-target visibility and rejected-budget cleanup, and compare the
new bytes, logical EOF and trailing append position.

### Foreground proximity sensor on its own native queue

An app can call `SensorManager::proximity_properties` without
enabling the sensor. `open_proximity` creates a separate foreground
queue so that motion and proximity reads cannot consume each other's
events. Enable and disable explicitly on the owning Rust worker. The
Looper receives Android's on-change events, in centimeters, with
the app's enable epoch and sensor handle checked where available.
A short or malformed batch never initializes unused caller slots.

A proximity reading may be binary. The bridge does not turn a distance
into a threshold, change screen power or audio policy, request a wake
lock, or use ambient monitoring. See [NDK proximity sensor](https://developer.android.com/ndk/reference/group/sensor#asensor_type_proximity)
and [AOSP reporting modes](https://source.android.com/docs/core/interaction/sensors/report-modes).

Strict memfd creation reports `Unsupported` if the runtime libc has no
entry point or the kernel rejects the fixed non-executable creation
flags with an unavailable error. The original native error is retained
as context and `StrictMemfdUnavailable::find` returns `Some`. An invalid
debug name, permission denial, descriptor limit, or failed seal validation
is not reclassified as unavailable (`find` returns `None`). Use
`probe_support` for the specific libc/kernel result. This never retries
with weaker flags. A host test substitutes fixed libc responses at the
library boundary; it is not a run on an old Android kernel. See
[Linux memfd_create](https://man7.org/linux/man-pages/man2/memfd_create.2.html)
and [the kernel's non-executable memfd policy](https://www.kernel.org/doc/html/latest/userspace-api/mfd_noexec.html).

The real Linux strict-seal fixtures may report an explicit unavailable
result when run on an older development kernel. Hosted CI sets
`LUTINRS_REQUIRE_STRICT_MEMFD_FIXTURES=1` to make the positive native
fixtures mandatory. Unexpected permission, resource or seal-verification
failures are errors everywhere; simulated library classification tests
run independently of real strict-seal support.
