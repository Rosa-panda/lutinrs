# Android native allocator accounting

`NativeHeapSnapshot::snapshot` calls Android Bionic's native allocator
once and exposes the same three fields as Android's public Debug
native-heap getters. It does not infer totals from field arithmetic
or query the managed heap, RSS, or PSS. Bionic documents these counters as
advisory and unsuitable for exact accounting. Counters depend on allocator
implementation and may change due to other threads. A sample may take
allocator locks; do not use it in a hard real-time callback.

The Android layout is a C struct of ten size_t fields, deliberately
not the legacy glibc mallinfo ABI. CI checks layout and function
prototype against four Android ABI headers. A host synthetic test
checks exact field mapping; API 35 brackets each SDK getter with two
native observations to accommodate allocator activity. It does not
claim any reduction in memory usage.

Sources: [Bionic malloc.h](https://android.googlesource.com/platform/bionic/+/refs/heads/master/libc/include/malloc.h)
and [Android Debug native implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/core/jni/android_os_Debug.cpp).
