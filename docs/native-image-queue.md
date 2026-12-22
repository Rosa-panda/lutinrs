# App-owned RGBA producer/consumer

Direct `AImageReader_newWithUsage` and the reader's own native producer
window let an application hand frames from Rust-owned bytes to the Android
buffer queue and borrow the acquired image without a second copy. Tight native strides use one copy; padded rows preserve native padding. The
queue deliberately has no API accepting external producer handles,
camera inputs, display capture or other-app content. The safe post path
initializes every visible RGBA byte, rejects invalid dimensions/size and
applies one-in-flight backpressure before attempting a native producer lock.
Android's application-controlled BufferQueue can drop an earlier posted
buffer when multiple frames are pending (the initial emulator fixture
observed a row mismatch with two outstanding posts). To avoid exposing
incorrect FIFO ordering, this interface now requires acquire/release before
another post. The native `maxImages` setting is separate from this lossless
application-side budget.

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
and [Android BufferQueue producer source](https://android.googlesource.com/platform/frameworks/native/+/776399cd109d54ed2ac9dfff71a18fbf2a37f5b9/libs/gui/BufferQueueProducer.cpp), [Android 15 AOSP NdkImageReader.cpp](https://android.googlesource.com/platform/frameworks/av/+/refs/tags/android-security-15.0.0_r8/media/ndk/NdkImageReader.cpp).
NDK ABI assertions cover all four targets. Host row-layout tests check
unpadded final rows and exact bounds; the disposable emulator fixture uses
7×5 synthetic byte patterns, verifies single-in-flight backpressure and three distinct frame contents in order,
and reads only this private allocated frame queue. No camera or screen data
or real device performance is involved.

## Native readiness without producer polling

Before posting, attach the optional image readiness channel. The public
[AImageReader listener](https://developer.android.com/ndk/reference/struct/a-image-reader-image-listener)
writes only bounded nonblocking app-owned wake bytes. It never acquires an
image, reads pixels, calls an app closure, or changes the single-flight
producer contract. Register a duplicate of the receive descriptor with
your Looper, drain readiness, and try acquiring on the owner thread.
A wake is advisory rather than a frame count. Stopping or dropping the
queue disarms the Rust token and closes the notification channel.
The smoke test requires real wake delivery for private synthetic frames
and verifies explicit close, reattachment, and drop.
