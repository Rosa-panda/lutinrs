# Architecture and acceptance criteria

LutinRS is an Android-to-Rust bridge, not a UI framework or a replacement for
the NDK or jni-rs. An application should be able to consume it without copying
Lutin code or adding Java/Kotlin source for the supported callback shapes.

| Boundary | Responsibility | Verification |
| --- | --- | --- |
| `spec` (host and Android, default features) | Validate method and class descriptors; derive binary name and JNI signatures from the same declaration | Host unit tests, malformed input, 16-bit format limits |
| `dex` (internal, host-friendly) | Produce deterministic DEX for an interface implementation or manifest subclass | Original format tests, binary equality for unchanged fixtures, Android build-tools parser |
| `runtime` (optional) | Load the app-owned image, prepare and register native bindings, retain the class and allocate instances | Host binding validation; ARM64 compile; true Android callback/lifecycle checks before stable release |
| Consumer/packaging (outside core) | Own Android thread/lifecycle policy, manifest, packaging, signing and app behavior | Standalone APK, manifest/signature inspection, clean project integration, device smoke |
| Measurement (before performance claims) | Separate build-time emission, cold load/register and hot callback delivery | Same device, APK profile, API level and callback workload; report count, median and tail |

## Invariants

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
  contacting the JVM. Runtime Java exceptions are returned through jni-rs.
- New APIs should be additive while the private toolkit becomes a public
  library. No empty platforms or unimplemented features in public APIs.

## First working slice

The independent Runnable sample shares one const declaration between its
build script and Android consumer. It packages through cargo-apk with no
custom APK patching. The manifest subclass writer exists, but a portable
manifest-component packaging example and API-level matrix are separate
follow-ups, not first-slice capabilities. No general assembler, arbitrary
external code loading, or GUI backend is in scope.

## Upstream sources reviewed for this slice

- [JNI RegisterNatives specification](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html#registernatives):
  registration is a table of name, signature and function pointer; method
  lookup does not make a mismatched native function ABI safe.
- [jni-rs v0.22 NativeMethod](https://docs.rs/jni/latest/jni/struct.NativeMethod.html):
  reuse the established JNI types and keep its raw ABI safety contract.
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

## Future changes

Every Android feature PR names the exact upstream revision or spec, explains
what differs here, and documents host/target/APK/device results separately.
Next: add a manifest-subclass example and real-device compatibility tests.
Record benchmark results only with a repeatable device baseline.
