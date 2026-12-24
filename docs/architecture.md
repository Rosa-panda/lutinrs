# Architecture and acceptance criteria

LutinRS is a Rust implementation of the Android framework bridge, not a UI
framework or a replacement for the Android SDK or NDK. Its owned low-level
layer calls only the system-provided ABI. The existing feature-gated jni-rs
adapter is transitional; it remains the comparison path until a direct Rust
replacement passes the same Android acceptance checks. An application should be able to consume it without copying
Lutin code or adding Java/Kotlin source for the supported callback shapes.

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

## First working slice

The independent Runnable sample shares one const declaration between its
build script and Android consumer. It packages through cargo-apk with no
custom APK patching. The manifest subclass writer exists, but a portable
manifest-component packaging example and API-level matrix are separate
follow-ups, not first-slice capabilities. No general assembler, arbitrary
external code loading, or GUI backend is in scope.

## Upstream sources reviewed for this slice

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

## Scope and fill order

1. **Foundation:** project scaffolding, typed declarations, host emission and
   an independent Android sample. Keep the low-level JNI escape hatch; do
   implement the required system ABI, not unrelated convenience APIs.
2. **Framework calls and lifetime:** API-level requirements, Activity/context
   ownership, UI-thread work and callback cleanup. Keep Android policy,
   app state and privileged features outside the emitter. Validate lifecycle
   changes such as rotation, stop, recreation and duplicate registration.
3. **Components:** separate examples for interface callbacks and manifest-
   instantiated receivers. Add packaging validation before supporting
   additional component shapes; never auto-change permissions.
4. **Conveniences:** only add specific typed platform wrappers after comparing
   AOSP behavior and existing Rust libraries. Keep new APIs feature-scoped
   and benchmark cold registrations separately from callback dispatch.

The first CLI reads Clap's [derive subcommand examples](https://docs.rs/clap/latest/clap/_derive/_tutorial/)
and takes the scaffold idea from [cargo-generate](https://github.com/cargo-generate/cargo-generate).
Unlike a general template runner, the starter uses audited, local files,
substitutes only a valid package name and fixed public Git revision, and
does not run template hooks. Cargo's [workspace](https://doc.rust-lang.org/cargo/reference/workspaces.html)
keeps host tooling separate from the target library.

## Future changes

Every Android feature PR names the exact upstream revision or spec, explains
what differs here, and documents host/target/APK/device results separately.
Next: add a manifest-subclass example and real-device compatibility tests.
Record benchmark results only with a repeatable device baseline.


### AAC decoder reuse after drain

`NativeAudioCodec::restart_drained_aac` keeps one app-owned synchronous decoder for
another same-configuration segment after both ends have reached EOS. It does not
flush an uninitialized codec, flush an encoder, reset an external PCM queue, or
take the place of reconfiguration. Failure poisons the old instance; use a new
decoder when changing configurations or when a device does not support this reuse.

References: [Android MediaCodec flush/CSD contract](https://developer.android.com/reference/android/media/MediaCodec#flush()),
[AOSP NDK wrapper at eff2f387a3](https://android.googlesource.com/platform/frameworks/av/+/eff2f387a3/media/ndk/NdkMediaCodec.cpp),
and [Media3 1.5.1 renderer](https://github.com/androidx/media/blob/1.5.1/libraries/exoplayer/src/main/java/androidx/media3/exoplayer/mediacodec/MediaCodecRenderer.java),
which accounts for component-specific EOS flush workarounds. The emulator fixture
uses disjoint timestamps, drains both segments, and checks PCM delivery after reuse;
it does not measure startup savings or validate physical codec components.

For app-owned AAC containers the selected extractor can also call
`AacMediaExtractor::rewind` after EOS: it seeks to the native start, returns the
actual unconsumed sample, and leaves the decoder and downstream PCM state to
the caller. The fixture drains the same native extractor/codec pair twice
without reopening either resource or staging AAC bytes in Rust. The
[NDK media API](https://developer.android.com/ndk/reference/group/media) and
[AOSP extractor wrapper](https://android.googlesource.com/platform/frameworks/av/+/eff2f387a3/media/ndk/NdkMediaExtractor.cpp)
describe the native seek; as in
[Media3 1.5.1 progressive playback](https://github.com/androidx/media/blob/1.5.1/libraries/exoplayer/src/main/java/androidx/media3/exoplayer/source/ProgressiveMediaPeriod.java),
the actual seek position can differ from the requested time.
