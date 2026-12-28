# How the bridge is put together

For people changing LutinRS itself. An application starts from
[AGENTS.md](../AGENTS.md) and [rust-ui.md](rust-ui.md).

`ui` describes framework widgets in Rust and is built on `raw`, a direct JNI
layer that calls only the system-provided ABI. `native` wraps public NDK
resources. Android needs a few classes for its callbacks; those are emitted as
DEX by Rust, so no Java or Kotlin is compiled. The feature-gated jni-rs adapter
(`runtime`) remains for comparison.

| Boundary | Responsibility | Verification |
| --- | --- | --- |
| `spec` (host and Android, default features) | Validate method and class descriptors; derive binary name and JNI signatures from the same declaration | Host unit tests, malformed input, 16-bit format limits |
| `dex` (internal, host-friendly) | Produce deterministic DEX for an interface implementation or manifest subclass | Original format tests, binary equality for unchanged fixtures, Android build-tools parser |
| `raw` (dependency-free Rust) | System JNI ABI, scoped references, class loading, VM ownership, Activity calls | JNI spec plus actual NDK headers for supported ABIs; thread-affinity contract tests |
| `binding` (direct, default features) | Validate metadata and load/register the embedded app class with scoped ownership | CheckJNI parts and Android target builds; ART acceptance separate |
| `runtime` (transitional optional adapter) | Load the app-owned image, prepare and register native bindings, retain the class and allocate instances | Host binding validation; ARM64 compile; true Android callback/lifecycle checks before stable release |
| Host CLI (separate workspace package) | Validate and emit from TOML; generate a pinned stand-alone template | CLI end-to-end tests, no overwrite; scaffold into a fresh directory and build from Git |
| Consumer/packaging (outside core) | Own Android thread/lifecycle policy, manifest, packaging, signing and app behavior | Standalone APK, manifest/signature inspection, clean project integration, device smoke |
| Measurement (before performance claims) | Separate build-time emission, cold load/register and hot callback delivery | Same device, APK profile, API level and callback workload; report count, median and tail |

## Invariants

- The owned ABI code is Rust-only and must not link a third-party bridge.
  Verify each slot and calling convention against the Android NDK headers.
- Build scripts work without the `runtime` feature. No Gradle or platform
  coupling in class/method declarations or format validation.
- Load only DEX emitted from trusted declarations bundled with the app.
  Only a successful load/registration yields a reusable class.
- No signature formatting, code generation, or class loading on the callback
  path. Reuse registration per appropriate class-loader/lifecycle scope; the
  sample owns this cache instead of imposing a global loader on every app.
- A native function pointer remains an unsafe boundary: neither the Android
  registry nor matching strings prove Rust's calling convention, argument
  layout or lifetime. No Rust unwind may escape the JNI entry point.
- Preflight rejects missing, duplicate, unknown and null bindings without
  contacting the JVM. Direct calls report exceptions without clearing them on a borrowed Java frame. A newly attached worker reports any exception left at detach.
- New APIs should be additive while the private toolkit becomes a public
  library. No empty platforms or unimplemented features in public APIs.

## Upstream sources reviewed

- [JNI function table specification](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html)
  and [Android JNI guidance](https://developer.android.com/ndk/guides/jni-tips):
  the direct layer uses GetVersion at slot 4 and ExceptionCheck at slot 228,
  and keeps the environment on its attached thread. Compare this against
  the NDK `jni.h` rather than inferring the offsets from third-party code.
- [JNI RegisterNatives specification](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html#registernatives):
  registration is a table of name, signature and function pointer; method
  lookup does not make a mismatched native function ABI safe.
- [jni-rs v0.22 NativeMethod](https://docs.rs/jni/latest/jni/struct.NativeMethod.html):
  compare safety contracts and registration semantics; the default bridge owns its types.
- [webbluetooth-android runtime](https://docs.rs/crate/webbluetooth-android/0.0.3/source/src/runtime.rs)
  ([repository](https://github.com/eugenehp/webbluetooth)): it constructs
  owned names and signatures before the registration table and caches loaded
  classes. We keep strings alive through registration too, but derive the
  strings from the build spec rather than require a second signature table.
- [jni-min-helper Android adapter](https://docs.rs/crate/jni-min-helper/0.4.7/source/android.rs)
  ([repository](https://github.com/uglyoldbob/jni-min-helper)): keeps its
  class-loader/global references rooted and uses static bytes for a direct
  buffer. We use one Java-owned copy on the cold path, avoiding a borrowed
  direct buffer in the reusable API. We do not duplicate its generic proxy
  dispatcher or permission helpers.
- [Android loader API](https://developer.android.com/reference/dalvik/system/InMemoryDexClassLoader)
  and [cargo-apk](https://github.com/rust-mobile/cargo-apk): set the runtime
  floor and use standard APK tooling, owned by the sample rather than the core.
