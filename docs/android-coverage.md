# Android coverage and ownership

LutinRS is the Rust-owned adapter to Android's framework/NDK boundary. We
read official APIs and other libraries to check behavior and compare
approaches; their bridge code is not the design of our direct JNI core.
System-provided JVM/Android and SDK/NDK tooling remain prerequisites.

| Area | Works in this draft | Fill next, in this order |
| --- | --- | --- |
| Direct JNI ABI | Thread-bound environment, GetVersion, ExceptionCheck | Verified raw object/class lookups, scoped references, exception policy; then typed call arguments and return values |
| Native registration | Shared declaration and DEX generation; transitional adapter | Direct RegisterNatives plus class-loader identity and binding lifecycle, then remove the adapter from examples |
| Threading and Activity | Runnable smoke example; no separate task runtime | Direct VM attach ownership, main-thread dispatch, Activity recreation and cleanup |
| Framework components | Interface callbacks; manifest subclass DEX output | Manifest receiver packaging and device acceptance; then services/components when an app needs them |
| Framework and NDK calls | No broad convenience wrappers yet | Add small API-level-checked modules from actual app needs, e.g. system information, Intent extras and scoped file access |
| Tooling | Scaffold a pinned standalone app, validate declarations, emit DEX | Add explicit packaging checks and a device/benchmark command only as they become repeatable |

The default bridge crate has no third-party runtime dependency. The current
Runnable APK still uses feature-gated jni-rs for loading and registering the
generated class. The direct `raw` module does not. Do not promote the
transitional adapter to the final API, or claim we already replaced it.

## Verification checkpoints

- Rust direct ABI: compare the exact signatures, pointer layout and slot
  offsets against the JNI spec and Android NDK headers. Retain tests for
  thread affinity, null environments, missing entries and pending
  exceptions. An attached host JVM test verifies dispatch independently of
  our synthetic table, but does not substitute for Android execution.
- Compiler and linker success is not a device check. The smoke APK must
  deliver framework callbacks on a supported device before that path is
  marked stable.
- Measure start-up registration, Android enqueue/delivery and warmed native
  dispatch separately. Validate invocation counts and report device/API,
  profile, median and tail. No speed claims from tests or build times.


### First direct-ABI evidence

`ANDROID_NDK_HOME=/path/to/ndk sh tools/validation/check-ndk-jni-layout.sh`
checks slot offsets and prototypes with the NDK's compiler and header on
Android arm64, armv7, x86, and x86_64. This passed with NDK r27c.
A separate Linux OpenJDK 21 `-Xcheck:jni` probe reached both Rust calls and
returned a JNI version and a clear exception flag. This is host JVM
interoperability evidence, not an Android run. The script is verification
only; no C code is compiled into the bridge or sample APK.
