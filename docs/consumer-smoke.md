# External consumer smoke test

This checks a fresh Android Cargo project consuming LutinRS as a **public
Git dependency**, not as a path into this repository. It does not publish
anything to crates.io.

## API 35 end-to-end media smoke

The emulator workflow extends its generated app **outside** the checkout
with `tools/validation/consumer/prepare.py`, using the exact same public
Git revision for its Android and build dependencies. It adds a small
synthetic BT.709 AVC fixture, not the in-tree media harness. The clip
spans guest pages at an unaligned offset within an app-owned sealed
descriptor. The worker validates just that byte window, checks its
content after advisory page release, then passes the precise offset and
length to the native extractor. The app uses
public Rust bridge APIs to feed the extractor into a decoder and its own
YUV reader. It reads the color format of the specific decoder output
before submitting that frame, then checks every visible RGBA pixel
against the FFmpeg-decoded reference and verifies untouched row padding.
See the [NDK media contract](https://developer.android.com/ndk/reference/group/media)
and [AOSP's per-buffer format forwarding](https://android.googlesource.com/platform/frameworks/av/+/android-cts-9.0_r2/media/ndk/NdkMediaCodec.cpp).

The API 35 gate requires the Rust main-thread callback and a successful
media worker in the *same process* on two cold launches. The API 26
on-demand workflow retains the callback-only check. The API 35 worker
also probes the exact app-owned CPU-readable RGBA hardware descriptor.
Supported devices compare each initialized row against the ordinary output
after synchronous unlock; unsupported devices report an explicit skip.
A supported allocation, lock or conversion failure fails the gate. This is
not a GPU performance measurement or a physical-device check. See the
[Android NDK hardware buffer contract](https://developer.android.com/ndk/reference/group/a-hardware-buffer).

### ARM64 preflight

The API 35 workflow copies the unbuilt direct NativeActivity consumer
after generating `Cargo.lock`, then builds ARM64 from that exact source and
dependency resolution. It checks the lockfile against the emulator project before and
after packaging. The ARM64 gate checks Android package metadata, signature,
native library ABI, full embedded callback DEX, and 16 KiB ZIP/ELF load
alignment. It logs the APK and lockfile SHA-256 digests. These are
build and archive checks; they do not substitute for launching this app on a
physical ARM64 device.

After the emulator gate also passes, the run keeps the disposable test
APK, exact lockfile, full LutinRS revision and SHA-256 manifest as the
`lutinrs-direct-consumer-arm64-smoke` artifact for seven days. Run
`sha256sum -c SHA256SUMS` after download. This is a CI debug APK, not an
app update, a production signature or a release.

### Runtime evidence for a physical smoke run

The API 35+ acceptance App logs its running framework API, process
architecture and actual bionic page size on the main callback. The
emulator verifies the in-process value against `adb shell getconf PAGE_SIZE`.
An aligned package alone never proves it ran with that page size. See
[Android's page-size guidance](https://developer.android.com/guide/practices/page-sizes).

For a free physical-device batch, use the exact debug APK from the Actions
artifact and keep the APK digest and revision alongside the device result.
Capture [logcat threadtime](https://developer.android.com/tools/logcat#outputFormat)
for the consumer process. Use the actual device API and known app PID
from the selected launch, not the app's target SDK or a PID from another run:

```sh
python3 tools/validation/consumer/check_device_log.py \
  --pid <app-pid> --api <actual-api> --arch aarch64 <threadtime.log>
```

If an independent page-size result is available, add `--page <bytes>`.
A pass requires main-thread callback, software RGBA and hardware match or
explicit hardware absence in the same process. Truncated or unrelated logs
are not accepted. This checker does not distinguish an emulator from a
physical device; retain the device provider's evidence separately. No real
account, camera, or telephony data is read by the test App.

### Separate instrumentation option for an unchanged APK

The independent consumer is a pure NativeActivity package, with
`android:hasCode="false"` per the
[official NativeActivity example](https://developer.android.com/ndk/samples/sample_na).
It contains no top-level `classes.dex`; do not repackage it for a test service.
If supporting tools are available, prefer direct ADB on the original APK.
An alternative is the independently signed, permission-free
`lutinrs-independent-consumer-launch-driver` APK. It self-instruments and
uses [standard UiAutomation](https://developer.android.com/reference/android/app/UiAutomation#executeShellCommand(java.lang.String))
to launch only `dev.example.consumer.direct` twice on a disposable device.
It never changes or signs the consumer. Each result bundles bounded raw
logcat from the exact app PID, shell API, architecture and page size;
`check_launch_driver.py` runs the same independent acceptance checker on both.

The API 35 emulator runs this separate driver with the exact same installed
consumer APK as its ordinary ADB smoke test. A provider that supports
[additional APKs](https://docs.cloud.google.com/sdk/gcloud/reference/firebase/test/android/run#--additional-apks)
could install that unchanged consumer alongside the self-target driver.
This is not proof that Firebase will accept the pair, that a particular
project has free quota, or that an ARM64 physical test has run. Preserve the
provider device receipt, original APK hash and raw instrumentation output
before drawing a physical-device conclusion.

### Optional 16 KiB x86-64 emulator

Use the API 35 workflow's `test_16k` input or temporarily apply the
`android-16k-smoke` label before pushing the next pull-request commit. The normal emulator
and ARM64 archive checks stay unchanged. The extra run uses Android's
[experimental 16 KiB x86-64 emulator image](https://developer.android.com/guide/practices/page-sizes#set-up-the-android-emulator-with-a-16-kb-based-system-image)
and passes only when both the guest shell and the app's own bionic
call report 16384 bytes. It runs the direct consumer on two separate
launches, with the same JNI and AVC/RGBA requirements as the normal
image. This remains emulated; it is not evidence for a physical ARM64
kernel, performance, or a production build. Remove the PR label after a
batch if you don't need it to repeat on subsequent commits.

Recorded validation: [API 35 x86-64 emulator job](https://github.com/Rosa-panda/lutinrs/actions/runs/51305198101/job/158489981923)
at commit `e3b3ea75422eacd0200ad72f68d93657743aa2ef`. The ordinary guest reported 4096 bytes; the
experimental guest reported 16384 bytes in both independent launches.
The latter exercised the unaligned sealed clip mapping, exact-region AVC
decode, RGBA and hardware-buffer equivalence. Before starting the extra
guest, the workflow restores the current runner user's KVM access and
checks acceleration, because the first guest's working KVM access did
not guarantee that the second launch could open KVM.

The [separate ARM64 debug artifact](https://github.com/Rosa-panda/lutinrs/actions/runs/51305198101/artifacts/17650459409)
from this job passed package checks, not physical runtime testing. The
download expires on December 30, 2026; use a newer artifact or rebuild
the pinned commit after expiry.

## Generate the direct NativeActivity host

`lutinrs new my-app --rev <full-commit> --direct-native` generates the
same callback declaration and source pin but uses LutinRS's
`rust_native_activity!` and scoped `NativeActivityHandler` instead of the
`android-activity` crate. The default host remains available. The direct
host uses Android's live Activity and main-thread JNI frame only during
the lifecycle callback, with no stored environment or Activity reference.
The shared DEX callback still goes through documented Android
[Activity.runOnUiThread](https://developer.android.com/reference/android/app/Activity#runOnUiThread(java.lang.Runnable)).
On the direct host this callback can run synchronously on the already-main
thread; no worker JNI attachment or deferred ordering is implied.
See the [NDK NativeActivity contract](https://developer.android.com/ndk/reference/struct/a-native-activity)
and this repository's separate Rust-only NativeActivity example.

On API 35 CI builds both profiles in independent directories. It checks the
direct profile's lockfile has no `android-activity`, validates its signed
x86-64 APK, then runs the same callback/AVC evidence checker under a
separate test package. The ARM64 artifact is now the direct-host
`dev.example.consumer.direct` project, using exactly the x86-64 direct
profile's source and dependency lock. The emulator resolves the direct project's
MAIN/LAUNCHER, then starts that component with the launcher action and
category. ARM64 archive metadata must also declare that launcher. This does not prove that any cloud test
provider will launch it. Older default-host artifacts are distinct.
This profile is not a physical-device or performance claim.

### Opt in to a visible first frame

Add `--visible-frame` to the direct-native generation command. The callback
and pinned dependencies stay the same. The opt-in template posts an opaque
RGBA frame at window creation, resize and redraw. It uses the app's existing
`ANativeWindow` producer, writes only visible rows, and retains no window
or locked buffer after the callback. There is no render loop, platform
permission request, or Java source to integrate.

The separate generated test package is launched in two new API 35 processes
on the disposable emulator. The driver checks the main-thread Rust callback
and frame submission for the same PID, then checks the actual foreground
stripe colors before discarding the screenshot in memory. A post marker
alone does not verify presentation, and this is not a physical-device or
performance claim. The default direct and adapter smoke artifacts remain
unchanged.

## Run from outside the repository

Build the host CLI from the revision you intend to exercise, then generate
a new standalone project in an empty destination outside the checkout.
The commands below use the default `android-activity` adapter. Add
`--direct-native` to the generation command to select the Rust-owned
bootstrap instead. Both default starters are intentionally blank; verify
the callback in logcat before adding your own UI.

The generator supplies the APK manifest metadata, exact callback declaration,
build script, a minimal Rust Activity loop, and a packaged asset. The
full in-tree demo, its test-only cloud receiver, and its isolated
preferences fixture are not copied into the new application.

```sh
cargo build --locked -p lutinrs
REV="$(git rev-parse HEAD)"
# Use a revision already pushed to the public repository.
target/debug/lutinrs new consumer-smoke \
  --rev "$REV" --package-id dev.example.consumer \
  -o /path/outside/checkout/consumer-smoke
cd /path/outside/checkout/consumer-smoke
cargo generate-lockfile
cargo metadata --locked --format-version 1
cargo clippy --locked --target aarch64-linux-android -- -D warnings
cargo apk build
```

The generated app uses the same exact public Git revision for both build
and Android dependencies. Keep the generated lockfile thereafter. No
bridge sources or JNI/DEX internals should be copied manually.

Inspect metadata: one `lutin-android-bridge` package should resolve to the
expected URL and exact Git revision. Build scripts use the host dependency;
the app uses its Android dependency with no extra bridge features. See
[Cargo source pinning](https://doc.rust-lang.org/cargo/reference/specifying-dependencies.html#choice-of-commit)
and [feature resolver behavior](https://doc.rust-lang.org/cargo/reference/features.html#feature-resolver-version-2).

## Device acceptance, separately

Use the APK from **this** build on an ARM64 device at API 26 or later:

```sh
adb install -r target/debug/apk/consumer-smoke.apk
adb shell am force-stop dev.example.consumer
adb shell am start -n dev.example.consumer/android.app.NativeActivity
adb logcat -s lutinrs-demo:I
```

If the previous demo was signed by a different debug key, Android may reject
`install -r`. A disposable test device or profile is preferred. Only remove
the previous demo if its data may be discarded.

Look for `Android delivered Runnable.run() to Rust` for the fresh launch
and no bridge-bind error. To check a second delivery, repeat the force-stop
and launch of **this demo package only**. Foregrounding the existing Activity
need not submit a second callback. This is a correctness smoke test, not
a benchmark; the callback includes a log write.

## Recorded cloud evidence

The first (transitional-adapter) external integration run pinned both dependency roles to draft
PR #1 code commit `b40f01be7e12942fd58d788cda2e5e0c47e0a244` using Rust 1.100.1,
cargo-apk 0.10.0, and Android build tools 35.0.0. Git source resolution,
locked ARM64 lint, build, APK signature and DEX inspection all passed.
Device acceptance has not been run. This draft pin is a test artifact, not
a stable version recommendation.

The direct-bridge starter was separately generated in a clean directory and
pinned to `7ae6d8c78d66f25aba1215bb6f445cf4bef0205c`. Both dependency roles resolved
to the same public commit. Locked ARM64 Clippy and APK packaging with
NDK r27c, cargo-apk 0.10.0, and build tools 35.0.0 passed. The debug APK
verified with signature schemes v2/v3; its minimum API was 26. The 424-byte
callback DEX was found exactly once in the ARM64 library inside the APK and
decoded as the expected Runnable implementation. This did not run on ART.

## Free cloud runtime test

The [Android emulator workflow](../.github/workflows/android-emulator.yml)
uses a standard Linux GitHub-hosted runner, KVM, and an Android 35 x86-64
system image. It builds a separate x86-64 APK, starts the demo in two fresh
processes, and requires one Rust callback on each app's main thread. This is
an ART runtime/restart check, not an ARM64-device or performance test.
The ARM64 package verdict and real-device verdict stay separate; running
on a cloud physical device additionally requires access to a provider
such as [Firebase Test Lab](https://firebase.google.com/docs/test-lab).

## Verify the APK from a pinned standalone build

This command uses the Android SDK's [apksigner](https://developer.android.com/tools/apksigner)
and aapt, like the existing cargo-apk tooling, rather than implementing
signing or Android manifest decoding again. It additionally checks the
explicit package/API/ABI, ELF architecture, and exact callback DEX in the
APK's native library. Pass the DEX from this same build, not a second
regeneration or a file from a previous build.

```sh
python3 tools/validation/check_callback_apk.py \
  --build-tools "$ANDROID_HOME/build-tools/35.0.0" \
  --apk /path/to/demo.apk --package dev.lutinrs.runnable --min-api 26 \
  --abi arm64-v8a --library liblutinrs_runnable_demo.so \
  --dex /path/to/target/aarch64-linux-android/debug/build/BUILD_ID/out/callback.dex
```

For a standalone app, substitute the package ID and native library filename
shown by its build. The command reads at most a 256 MiB APK, 128 MiB native
library and 1 MiB callback DEX. It is read-only and does not install or run
the APK. Bundle stale or differing DEX is an error, even when signing works.

## Reproducible Firebase-compatible smoke APK

The disposable Robo launcher is now repeatable rather than relying on a
manually edited APK. It is deliberately limited to the in-tree Runnable
demo, not a general APK repackager. Android's normal launcher Activity has
a small generated DEX subclass of NativeActivity, produced by
`tools/lutinrs/specs/cloud-activity.toml`. The native library is the exact
one from the source APK. No Java/Kotlin compilation or runtime bridge
dependency is added. Only the fixed demo package, single native library
and matching callback DEX are accepted.

After building the ARM64 demo as above and the host CLI (`cargo build
--locked -p lutinrs` at the repository root), use the exact callback DEX
from that build:

```sh
python3 tools/validation/build_cloud_smoke_apk.py \
  --source-apk examples/runnable/target/debug/apk/lutinrs-runnable-demo.apk \
  --callback-dex /path/to/that/build/out/callback.dex \
  --lutinrs target/debug/lutinrs \
  --build-tools "$ANDROID_HOME/build-tools/35.0.0" \
  --android-jar "$ANDROID_HOME/platforms/android-35/android.jar" \
  --abi arm64-v8a --output /path/to/cloud-smoke.apk
```

The packaging flow follows the same SDK tools used by
[ndk-build 0.10.0](https://docs.rs/crate/ndk-build/0.10.0/source/src/apk.rs):
aapt, zipalign and apksigner. The tool creates its own temporary debug key,
never overwrites an output, and verifies the resulting signature,
alignment, manifest launcher, native library and embedded callback DEX,
and both exact generated DEX files (launcher and app-local non-exported receiver). It is for disposable test installs only
and must not be used as a production build or update signature. Plain
Robo launches are configured to exercise storage, resources, isolated preferences,
retained class bindings, the Runnable callback, and the app-local receiver,
but do not automatically supply the explicit synthetic Intent extras used by the emulator. No
cloud device is allocated by the packaging tool.

The emulator also cold-launches the disposable cloud Activity with only the
normal MAIN/LAUNCHER Intent. It requires preference/resource/retention/storage
and both callback markers, with no explicit-Intent-extras success marker.
Thus the plain Robo test shape can be checked for free before using
physical-device quota, although it is still not a physical test.

### 16 KiB alignment of 64-bit APKs

For the pinned Android NDK r27c, app build scripts apply both
[Android's recommended 16 KiB link arguments](https://developer.android.com/guide/practices/page-sizes#compile-r27)
to the final 64-bit Android shared library, not to host builds or consumers'
dependencies. A stock ARM64 build of the generated consumer, Runnable and
standalone NativeActivity used 4 KiB ELF LOAD alignment before this change,
even though their signed archives already passed 16 KiB ZIP alignment. Both
conditions now have an independent acceptance check using NDK readelf and
SDK zipalign. Binary alignment is not runtime testing on a 16 KiB device.
Existing applications linking the library should set their own final native
linker flags if their build system does not already handle this.

The evidence contract is one submission per process, not one Activity
instance. Android can [recreate an Activity on configuration changes](https://developer.android.com/guide/topics/resources/runtime-changes)
before the cold launch settles. The acceptance-only preparation adds a
process latch before the bridge submission; the generated application
starter itself remains unchanged. A failed attempt still emits an error,
and the validator still rejects duplicate or conflicting evidence. A
force-stop and a new PID intentionally run the acceptance again.
