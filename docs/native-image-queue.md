# App-owned RGBA producer/consumer

Direct `AImageReader_newWithUsage` and the reader's own native producer
window let an application hand frames from Rust-owned bytes to the Android
buffer queue and borrow the acquired image without a second copy. The
queue deliberately has no API accepting external producer handles,
camera inputs, display capture or other-app content. The safe post path
initializes every visible RGBA byte, rejects invalid dimensions/size and
applies bounded backpressure before attempting a native producer lock.

The image guard owns one exact acquired image and borrows the queue so
the native reader and producer cannot be deleted or reused while a view
exists. Format, crop, plane count, pixel stride, byte row stride and final
visible row length are validated; padding is never read. Native availability
is a normal nonblocking status, but the system may need a producer fence.
For this initial FIFO layer, callers own the worker's scheduling and
consume/discard each received image; no perpetual reader loop. Forgetting a
guard blocks queue reuse rather than reading an invalid image pointer.
Reader deletion follows release of the wrapper's extra producer reference.

References: [NDK Media / ImageReader](https://developer.android.com/ndk/reference/group/media)
and [Android 15 AOSP NdkImageReader.cpp](https://android.googlesource.com/platform/frameworks/av/+/refs/tags/android-security-15.0.0_r8/media/ndk/NdkImageReader.cpp).
NDK ABI assertions cover all four targets. Host row-layout tests check
unpadded final rows and exact bounds; the disposable emulator fixture uses
7×5 synthetic byte patterns, verifies queue-full handling and FIFO ordering,
and reads only this private allocated frame queue. No camera or screen data
or real device performance is involved.
