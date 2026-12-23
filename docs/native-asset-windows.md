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

`AtomicAppFile::begin_from_asset_region` stages a checked stored window
on a worker, using the library's native [sendfile extent transfer](https://man7.org/linux/man-pages/man2/sendfile.2.html).
The caller sets the maximum bytes before any stage is created. A dropped
stage leaves the previous app file intact; only an explicit commit
publishes the exact window. The crate never hands the underlying APK
descriptor to the caller, and positional transfer preserves the asset
cursor. This avoids a Rust payload buffer, not necessarily all kernel
copying. The Android fixture checks budget refusal, abort, previous-file
visibility until commit and checked output bytes.
