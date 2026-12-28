# LutinRS: Rust Android integration toolkit

LutinRS connects Rust applications to the Android framework without copying
JNI bridges between projects. It combines a host CLI, a typed declaration
layer, DEX generation, direct JNI registration, and an independent Android
application template. It does not replace the SDK, NDK, or your UI toolkit.
LutinRS owns Rust-side public JNI and NDK ABI calls and their lifetimes,
including the independent Rust-only NativeActivity bootstrap. The original
Runnable/receiver demo separately uses android-activity for its bootstrap;
the independent NativeActivity example does not. This is a developing
foundation, not a claim of complete Android API or device coverage.

[Android call media guide](docs/call-media.md): per-network UDP paths,
Camera2 to AVC, video adaptation, AAudio voice input, optional platform
effects and measured offscreen 1080p60 / 1440p30 encoder results.

[Build a native Android UI in Rust](docs/rust-ui.md) with `ui_app!`: keyed updates,
virtual lists, editable text, images and gestures. [Background tasks](docs/rust-ui.md#background-tasks)
notify the UI without polling. Use [foreground services](docs/rust-ui.md#foreground-services-and-vpn)
for user-visible work that outlives an Activity. The [system picker and file manager APIs](docs/rust-ui.md#system-document-and-permission-results)
include bounded imports and cancellable, byte-confirmed duplicate analysis.

## Library features (0.2.0-dev.1)

The library targets Rust 1.99 or later. The default set keeps the native
APIs available without adding any dependencies. To omit optional modules,
set `default-features = false` and opt back in as needed:

```toml
[dependencies]
lutin-android-bridge = { path = "../lutinrs", default-features = false, features = ["socket-io"] }
```

| Feature | Default | Scope |
| --- | --- | --- |
| `socket-io` | yes | Dual UDP paths, plus Android/Linux socket diagnostics and batching |
| `media-codec` | yes | Video adaptation, Android Camera2 recording, AAC/AVC codecs and MP4 I/O |
| `vulkan` | yes | Android Vulkan instance, queue, image and readback helpers |
| `runtime` | no | Optional jni-rs adapter |

NativeActivity, direct JNI/DEX, EGL and YUV conversion remain available
without those features on their supported targets. `NativeFacility` describes
platform API eligibility, not which Cargo features were built. This is an
unpublished development version; use a path or a pinned Git revision.

## Toolchain and native foundations

| Piece | Current capability |
| --- | --- |
| Host CLI | Generate a standalone app; validate callback TOML and emit DEX |
| Descriptor/core library | Interface declarations, JNI signatures and deterministic DEX |
| Rust system-ABI layer | Direct JNI references, class loading, registration, VM attachment and Activity dispatch |
| Native events / graphics | Direct ALooper, app input queue, ANativeWindow, AHardwareBuffer, EGL contexts, app-owned EGLImage and completion fence, private RGBA queue, native frame timing |
| Native resource / workload | App memory/configuration callbacks, sealed shared memory, motion/thermal signals and app-local NDK trace sections |
| Native audio / media | Direct AAudio output and SPSC PCM, AAC MediaCodec, app-owned MP4 mux/extract |
| App-owned call core | Public Telecom account and audio-call descriptor preparation, Rust transaction state, exact DEX callback declarations, one-shot Consumer acknowledgement; no carrier call access |
| Private app IPC | Non-exported app Services, local Binder parcels, and owned descriptor channels; no global service discovery |
| Transitional runtime adapter | Optional jni-rs comparison path; not used by the current starter |
| Packaging | Installable Runnable/receiver smoke app and independent Rust-only NativeActivity example |
| Verification | Host CheckJNI, Rust tests/lint, four-ABI NDK header comparisons, disposable Android emulator; physical-device acceptance separate |

The CLI parses TOML and builds starters; neither Clap nor TOML is linked
into Android apps. The native DEX writer is the only emitter.

```sh
cargo run --locked -p lutinrs -- --help
cargo run --locked -p lutinrs -- capabilities --api 35 --abi arm64-v8a
cargo run --locked -p lutinrs -- validate tools/lutinrs/specs/runnable.toml
cargo run --locked -p lutinrs -- emit tools/lutinrs/specs/runnable.toml --output callback.dex
REV="$(git rev-parse HEAD)" # use an already pushed public revision
cargo run --locked -p lutinrs -- new my-app --rev "$REV" --package-id dev.example.myapp
cargo test --workspace --locked --all-features
```

Choose a Git commit with the direct binding API required by the current template.
`new` stamps the exact same commit into the host and Android dependency
entries without fetching or executing it; the new app's Cargo build resolves
that revision. It refuses an existing destination. To inspect the available
declaration shapes, see the [TOML examples](tools/lutinrs/specs).
Emitting a manifest-class DEX is not the same as injecting or signing an APK.

## Use DEX generation in an existing Android app

For an emitter-only dependency, pin a full LutinRS Git revision and set
`default-features = false`. Use `manifest_class` from a host build dependency
for a manifest-instantiated receiver, and `interface` where the app
generates its runtime callback class. The public-entry tests separately
parse the receiver's exact `onReceive(Context, Intent)` and its library-loading
initializer and superclass constructor, and all four predictive Back descriptors, according
to the [Android DEX file format](https://source.android.com/docs/core/runtime/dex-format).

Keep your app's existing JNI registrations, packaging, and signing
in place. These LutinRS tests check emitted shape, not byte parity with
another emitter, widget delivery in your app, or predictive Back dispatch.

## Start a new app with the Rust-owned NativeActivity

Use `--direct-native` for an app that uses LutinRS's Rust-owned Activity
bootstrap without the `android-activity` adapter. From a publicly pushed
checkout, pin the revision and generate a new project:

```sh
REV="$(git rev-parse HEAD)"
cargo run --locked -p lutinrs -- new my-app --rev "$REV" --direct-native \
  --package-id dev.example.myapp
cd my-app
cargo apk build
```

The default direct starter is a callback smoke app and deliberately draws
nothing. Look for `Android delivered Runnable.run() to Rust` in logcat
after launching, not just a successful compile. For a copyable visible
start, add `--visible-frame` next to `--direct-native`. That opt-in variant
draws a static amber stripe on a dark window and keeps no window or locked
buffer beyond the callback. See the
[direct-host setup and evidence](docs/consumer-smoke.md#generate-the-direct-nativeactivity-host).

## Run the in-tree callback smoke (adapter)

`examples/runnable` uses the separate `android-activity` adapter with the
system NativeActivity and Runnable. A Cargo build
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

### Find the right boundary

| If your app needs… | Start here | Ownership contract |
| --- | --- | --- |
| Receive an image share into a private worker stage | [Incoming image import](docs/incoming-image-import.md) | Confirm selection, keep the temporary grant alive, bound the transfer, and validate before accepting the image |
| Post or update one app-owned notification | [Ordinary notification updates](docs/native-notification-updates.md) | Keep one stable ID; channel, permission, and presentation remain with Android |
| Receive Activity callbacks in Rust | [Generated Activity recipe](docs/native-activity-callback-recipe.md) | Opt-in Android DEX; no change to the default NativeActivity starter |
| A Rust endpoint behind an Android Service | [App-private Services and Binder](docs/native-app-service.md) | Exact non-exported component; no ServiceManager publication; retain independent parcels and descriptors explicitly |
| Graphics data on another Rust worker | [Native hardware-buffer channel](docs/native-hardware-channel.md) | Owned handles on an unnamed same-app socket; pixel data is not copied by the handoff and CPU/GPU synchronization is separate |
| Memory and configuration notifications | [Application callbacks and memory hints](docs/native-app-trim.md) | Exact Application, explicit unregister, and copied configuration values; callback and memory-hint acceptance are not RAM measurements |
| Local stream policy and readiness | [Native app-owned networking](docs/native-connectivity.md) | Only the supplied app socket changes; the option is not an application timeout or a performance guarantee |

The CLI's `capabilities --api … --abi …` can list the ABI floors for
these entry points without touching a device. An eligible API is not
proof an allocator, socket policy or app registration is available.

Pin a known verified commit rather than the moving development branch.
The [foundation PR](https://github.com/Rosa-panda/lutinrs/pull/1) and
[runtime follow-up draft](https://github.com/Rosa-panda/lutinrs/pull/2)
separate host/ABI/build results, synthetic Android emulator results, and
physical-device tests. Emulator success does not certify all Android
devices, protocols, or API levels.

### Wire the generated class

Add `lutin-android-bridge` to build-dependencies to generate one class
from validated class and method descriptors. Add it again as an Android
target dependency without extra features for direct runtime registration.
The generated minimal starter registers one class on its first successful
Resume per Activity and posts a Runnable. It does not copy the full
in-tree test harness or the demo-only receiver into a new application.

The host library also emits one manifest-instantiated class with an
accessible no-arg superclass constructor and a static native library load.
An app must package the output and provide its own manifest declaration
and matching JNI exports. The disposable cloud smoke package exercises
a generated non-exported app-local receiver; the minimal starter does
not include that receiver.

See [direct NativeActivity lifecycle](docs/native-activity.md) for the Rust-only bootstrap (separate example, no android-activity dependency). See [native shared memory and motion sensors](docs/native-memory-sensors.md). See [native event loop and graphics ownership](docs/native-event-graphics.md) and the [native subsystem roadmap](docs/native-subsystems.md) for deep extension boundaries.

See [Rust native audio architecture](docs/native-audio.md) and [native media codec/container](docs/native-media-codec.md) for the data plane, [Telecom](docs/telecom.md) for the app-owned call-layer boundary, [EGL and native frame timing](docs/native-egl.md), [private RGBA image queue](docs/native-image-queue.md), [direct Vulkan](docs/native-vulkan.md), [app-owned SurfaceControl](docs/native-surface-control.md), [app-local Binder](docs/native-local-binder.md), and [native workload adaptation](docs/native-workload-adaptation.md).
See [native default network callbacks](docs/native-connectivity.md) for the explicit Rust registration and cancellation contract.
See [read-only native camera metadata](docs/native-camera-metadata.md) for the app-owned camera metadata ABI.
See [borrowed native YUV and P010 planes](docs/native-yuv-planes.md) for scoped CPU reads, direct packed output, and optional app-owned image queues.
See [direct hardware-buffer CPU reads](docs/native-hardware-buffer-read.md) for initialized app-owned packed buffers.
See [native motion registration boundaries](docs/native-sensor-epochs.md) for app-scoped sensor restarts.
See [native thermal-headroom thresholds](docs/native-thermal-thresholds.md) for borrowed Android 15 thermal estimates.
See [structured native work reports](docs/native-structured-work.md) for measured ADPF feedback.
See [app descriptor diagnostics](docs/native-descriptor-limits.md) for the current process's fd limits and bounded census.

`native::NativeFacility` provides a typed minimum-API inventory. Its
host `capabilities` command emits the same inventory as TSV for an explicit
Android API and ABI. It does not query a device. The table describes each
facility's ABI, not an app's install or native build minimum. For example,
`native-activity` can be API-eligible at 25, but the current generated Runnable
and standalone NativeActivity APKs both declare `minSdk 26`.

API eligibility is not a guarantee of device support: optional resource
allocations, permissions, codec/driver capabilities and OS services must
still be checked. No platform-private APIs or permission bypass are part of
this library.

See [architecture and acceptance criteria](docs/architecture.md) for module boundaries,
upstream comparisons, and the conditions for verifying a new feature. See the
[Android coverage matrix](docs/android-coverage.md) for what is direct Rust
today and which runtime paths still need replacement.

## Scope and validation

- Host checks: `cargo test --workspace --locked --all-features`.
- Android compile: from `examples/runnable`,
  `cargo check --target aarch64-linux-android` with an SDK/NDK configured
  if required by the selected toolchain.
- Performance: do generation and registration outside the callback path.
  The runtime makes one startup copy into Java-owned memory. Measure
  startup separately from sustained callback cost on the same device and
  build mode before claiming a speedup.
- No generic Java assembler, custom activity framework, arbitrary downloaded
  code loading, permission bypass, or public crate release in this draft.
  The ordinary permission helper delegates app-owned requests to Android
  and its OS consent UI.

The DEX writer was adapted from the author's Lutin Android implementation.
The original format tests were retained with a stand-alone fixture.
LutinRS is available under the [MIT License](LICENSE); this does not change
the licensing or visibility of the separate Lutin repository.

References: [Android loader](https://developer.android.com/reference/dalvik/system/InMemoryDexClassLoader),
[cargo-apk](https://github.com/rust-mobile/cargo-apk),
[android-activity integration](https://docs.rs/android-activity/0.6.2/android_activity/struct.AndroidApp.html).
