# Native thermal-threshold snapshots

The Rust monitor can copy the public Android 15/API 35 thermal headroom
thresholds while holding the process manager. On API 35 Android owns a
cached array; Rust does not retain the pointer or free it. The runtime
API level comes from public Bionic, not the application's target SDK.
Android 16 and later may return caller-owned arrays, so this manager-
borrowed implementation does not call the function there.

The result distinguishes unavailable API, changed ownership contract,
unsupported device and a validated sparse snapshot. No threshold is
guessed for an omitted condition. Present values must be finite,
nonnegative, nondecreasing with status, and respect Android's severe
anchor at 1.0. The highest known threshold reached is an interpretation
of an estimate, not a measured temperature, CPU adjustment, guaranteed
prediction or permission to schedule background polling.

References: [Android NDK thermal contract](https://developer.android.com/ndk/reference/group/thermal)
and the [device API level header](https://android.googlesource.com/platform/bionic/+/refs/heads/main/libc/include/android/api-level.h).
The host fixture checks the sparse model. On API 35 the disposable emulator
checks either a real copied threshold report or explicit device refusal;
a refusal is not proof of thermal sensor thresholds.
