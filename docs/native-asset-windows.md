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
