# LutinRS: Android bridge for Rust

Initial version for apps that use the Android system APIs directly. Reuse the
Android callback bridge rather than copying Lutin's Android code. No app
UI toolkit, app state, network behavior, or user permissions are included.

## Try the standalone example

The example uses the system NativeActivity and Runnable. A Cargo build
script generates app-owned DEX, and the app registers the native method
once, then posts the callback to Android's UI thread. No Java or Kotlin
source is needed. The blank Activity is intentional: observe the callback
in logcat.

With the Android SDK, NDK, cargo-apk and a connected Android arm64 device
(API 26+), run from the example directory:

```sh
rustup target add aarch64-linux-android
cd examples/runnable
cargo apk run
adb logcat -s lutinrs-demo:I
```

Expected signal after launch: `Android delivered Runnable.run() to Rust`.
Reopen the app to check the callback still works. No device execution is
implied by a successful host or Android-target compilation.

## Use in another app

See the [stand-alone consumer smoke test](docs/consumer-smoke.md) for pinned
Git dependencies and the reproducible build and device-acceptance commands.

Add `lutin-android-bridge` to build-dependencies to generate one class
from validated class and method descriptors. Add it with `features =
["runtime"]` as an Android target dependency for runtime registration.
The example shows where to keep one registered class and how to post a
Runnable; other framework interfaces use their own method signatures.

The host library also emits one manifest-instantiated class with an
accessible no-arg superclass constructor and a static native library load.
An app must package the output and provide its own manifest declaration
and matching JNI exports. That packaging path is not exercised by the
Runnable APK.

See [architecture and acceptance criteria](docs/architecture.md) for module boundaries,
upstream comparisons, and the conditions for verifying a new feature.

## Scope and validation

- Host checks: `cargo test --all-features`.
- Android compile: from `examples/runnable`,
  `cargo check --target aarch64-linux-android` with an SDK/NDK configured
  if required by the selected toolchain.
- Performance: do generation and registration outside the callback path.
  The runtime makes one startup copy into Java-owned memory. Measure
  startup separately from sustained callback cost on the same device and
  build mode before claiming a speedup.
- No generic Java assembler, custom activity framework, arbitrary downloaded
  code loading, Android permission helpers, or public release in this MVP.

The DEX writer was adapted from the author's Lutin Android implementation.
The original format tests were retained with a stand-alone fixture.
LutinRS is available under the [MIT License](LICENSE); this does not change
the licensing or visibility of the separate Lutin repository.

References: [Android loader](https://developer.android.com/reference/dalvik/system/InMemoryDexClassLoader),
[cargo-apk](https://github.com/rust-mobile/cargo-apk),
[android-activity integration](https://docs.rs/android-activity/0.6.2/android_activity/struct.AndroidApp.html).
