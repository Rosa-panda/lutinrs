# App-private windows of stored APK assets

Android's [AAsset_openFileDescriptor64](https://developer.android.com/ndk/reference/group/asset#AAsset_openFileDescriptor64)
opens a descriptor and reports the exact start and length of a stored
asset. The surrounding APK stays inaccessible through `AssetRegion`.
`subregion` accepts a checked relative start and length, duplicates
only the underlying descriptor and starts the child's logical cursor
at zero. Nested windows are bounded by their immediate parent, and the
child remains readable after the parent is dropped. A zero-length
window at the end is valid. The data is not copied in creating a window,
and existing positional/scatter reads honor the child's own end.
Compressed entries use the separate Android stream path.

Sources: [AOSP Android 15 asset manager wrapper](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/native/android/asset_manager.cpp)
and [NDK asset contract](https://developer.android.com/ndk/reference/group/asset).
Linux tests cover an extent above 4 GiB. API 35 tests a real stored APK
asset, nesting, EOF and unchanged guard bytes/parent position.

`AtomicFile::begin_with(.., StageSource::AssetRegion { .. }, None)` stages a checked stored window
on a worker, using the library's native [sendfile extent transfer](https://man7.org/linux/man-pages/man2/sendfile.2.html).
The caller sets the maximum bytes before any stage is created. A dropped
stage leaves the previous app file intact; only an explicit commit
publishes the exact window. The crate never hands the underlying APK
descriptor to the caller, and positional transfer preserves the asset
cursor. This avoids a Rust payload buffer, not necessarily all kernel
copying. The Android fixture checks budget refusal, abort, previous-file
visibility until commit and checked output bytes.

### Cancel a stored asset transfer

`AtomicFile::begin_with(.., StageSource::AssetRegion { .. }, Some(counter))` retains the same
byte budget and private descriptor. It checks the supplied app event
counter around bounded (at most 1 MiB) positional native transfers.
The existing app file and original asset cursor are unaffected on
cancellation; the counter remains ready until its owner drains it.
Cancellation cannot interrupt a syscall already running. The default
non-cancellable path keeps its original maximum transfer size.

The native call follows [Bionic's sendfile64 declaration](https://android.googlesource.com/platform/bionic/+/f45bc14d5497c30bd43e22d025e3b88812b2baa4/libc/include/sys/sendfile.h).
Linux verifies cancel after one actual native chunk; the Android
stored-asset fixture verifies pre-signaled cancellation, exact output
after explicit commit, and an independent length budget. No storage
throughput or maximum blocking-time claim is made.

### Map a stored asset window in place

On Android, `AssetRegion::map_read(max_bytes)` borrows a read-only slice
of just the selected stored extent using `mmap64`. The mapping aligns
its file offset to the native page size, but the slice excludes padding.
It does not copy the payload or move the logical cursor. An empty window
maps nothing. This requires an immutable backing file, not just a
read-only descriptor; if that is uncertain, use `read_at`. Compressed
entries cannot use this descriptor path. See [`mmap(2)`](https://man7.org/linux/man-pages/man2/mmap.2.html)
and [the Android asset descriptor ABI](https://developer.android.com/ndk/reference/group/asset#aasset_openfiledescriptor64).

### Scatter a compressed asset range into caller slices

`AppAsset::read_exact_vectored_at` treats up to eight mutable slices as
one contiguous range, skipping empties. It validates the full extent
before modifying a slice and uses one positioning seek and one restore
for the batch. There is no Rust join buffer or request for a whole APK
asset buffer. An in-flight read failure can leave a partial prefix;
a cursor restoration error takes precedence. This is not a latency
claim, and the Android inflater can still perform internal buffering.

Host tests count the two seeks and simulate short reads. API 35 reads
a real deflated APK entry into separated buffers without moving its
final cursor. See the [NDK asset read/seek contract](https://developer.android.com/ndk/reference/group/asset)
and [AOSP compressed asset type](https://android.googlesource.com/platform/frameworks/base/+/HEAD/libs/androidfw/include/androidfw/Asset.h).

### Distinguish logical bytes from allocated bytes for private files

`AppFileAllocation::for_file` samples a live regular-file descriptor once.
For an Android/Linux [stat snapshot](https://man7.org/linux/man-pages/man3/stat.3type.html),
allocated bytes use the kernel's fixed 512-byte accounting unit, not the
preferred I/O block size or a volume fragment. Do not use this as unique
physical storage, a quota, or expected bytes freed: sparse and shared
extents, compression and concurrent writes can change the interpretation.
The report does not read bytes, seek or synchronize. The API 35 fixture
compares a synthetic sparse cache file with Android's
[Os.fstat](https://developer.android.com/reference/android/system/Os#fstat(java.io.FileDescriptor))
on the same descriptor. No hardware space or efficiency measurement.

`AtomicFile::commit_if_absent_with_allocated_limit` applies a caller's
allocated-byte cap at publication, after syncing the private inode and
before the atomic no-replace rename. A rejected stage is dropped, and a
potential existing target is untouched. This is not a quota or a bound
on space used while staging. A post-rename directory-sync error still means
the file may already be published. See Linux's separate
[file and directory sync requirements](https://man7.org/linux/man-pages/man2/fsync.2.html)
and the [no-replace rename](https://man7.org/linux/man-pages/man2/rename.2.html).
