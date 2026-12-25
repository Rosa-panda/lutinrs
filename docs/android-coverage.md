# Android coverage and ownership

LutinRS is the Rust-owned adapter to Android's framework/NDK boundary. We
read official APIs and other libraries to check behavior and compare
approaches; their bridge code is not the design of our direct JNI core.
System-provided JVM/Android and SDK/NDK tooling remain prerequisites.

| Area | Works in this draft | Next practical boundary |
| --- | --- | --- |
| Direct JNI and VM | Typed primitive/object/array calls, assignability and identity, frame-local/VM-owned guards, thread attachment and class/DEX registration | Expand only with exact ABI and exception tests |
| Native lifecycle and event loop | Rust-only NativeActivity bootstrap alongside the Runnable example, native windows and input queues, Looper, worker wake, timers and frame callbacks | More app-owned cancellation and re-creation fixtures |
| Framework and app resources | Private preferences, own package/configuration, app-local components, permission results, scoped document selection and [user-chosen save output](created-document-save.md) | Broaden public app-component arguments and denial paths |
| App filesystem and IPC | Atomic publication and preallocation on the private stage, file watches, direct regular-file range copy, app-local FD channel, sealed memory and per-process native Binder | Batch stream export through app-owned descriptors; no public peer discovery |
| Graphics and media | Own hardware buffers, EGL, Vulkan private-queue transfer and image readback, native media extraction from bounded app storage or sealed memory | Explicit Android-to-Vulkan image ownership and content-preserving transfer |
| Native image and camera metadata | Bounded NDK PNG/JPEG/WebP streams, caller-owned RGBA decode, native crop/alpha/animation, read-only camera sensor geometry and stream timing, HDR profiles, selected readiness and optional Looper wake | Expand producer interop; no capture in the fixture |
| Native audio | AAudio output callbacks, bounded PCM ring, separate hardware geometry, monotonic and boot playback timestamps, requested device readback, two-phase release, xrun tuning, decoder PCM ring feed, opt-in app focus-owned render gate, separate performance preference and actual mode, opt-in platform sample rate, and opt-in API 32 stream spatialization policy | Longer synthetic pipeline tests; do not infer device latency from the emulator |
| App-owned Telecom | Direct JNI account/attributes, read-only prepared account observation, user-mediated dialer handoff, one-shot platform acknowledgements, typed own-call disconnect requests, exact endpoint identities and app-origin activation/hold bookkeeping | Finish scoped creation and route-selection adapters; no carrier/private call access |
| App networking | Default-network lifecycle and policy, binding an own idle socket, time64 and queue losses on connected UDP, bounded native scatter/gather send and receive, typed TCP statistics and user timeout | Examples for app-owned event-loop integration; no peer discovery or global observation |
| Device and workload signals | Public sensor queue, thermal and performance-hint lifecycle | Expand public, explicitly app-scoped observation and release contracts |
| Tooling and packaging | Pinned standalone app generator, exact DEX and APK verification, 64-bit ELF/ZIP alignment checks | Batch physical tests separately from development emulator |

The CLI lists the app communication output gate separately from Android 14 Telecom: it still needs this app’s focus and runtime stream support. It also distinguishes Vulkan queue support, coherent readback,
private RGBA8 image readback, and controlled Android F16 readback. Native motion
batch projection is separate from the API 31 Java event-copy adapter. The
native batch row uses the toolkit package floor; it does not assert that a
particular input device reports every axis requested. The inventory also
lists hardware-backed half-float image decode
and sealed-memory media extraction separately from CPU decode and ordinary
descriptor extraction. These rows are minimum platform checks only; they do
not prove a device can allocate compatible buffers, use hardware acceleration,
or read an imported Android image on the GPU. See Android's
[Vulkan availability](https://developer.android.com/games/develop/vulkan/native-engine-support)
and [NDK image decoder](https://developer.android.com/ndk/reference/group/image-decoder)
contracts; the kernel's no-execute seal remains a separate runtime check.

The bridge's default runtime path is implemented in Rust, without a
third-party JNI wrapper. The Runnable example keeps android-activity for
bootstrap; the independent NativeActivity example uses the Rust-owned
entry and callbacks. Neither path is evidence of privileged or hidden API
coverage. See the subsystem guides for version floors and fixture limits:
[Android lifecycle](native-activity.md), [audio](native-audio.md),
[Telecom](telecom.md), [event and graphics](native-event-graphics.md),
[codec](native-media-codec.md), [image pipeline](native-image-queue.md),
[camera metadata](native-camera-metadata.md), [IPC](native-local-binder.md),
[storage and memory](native-memory-sensors.md), [network data plane](native-connectivity.md) and
[consumer packaging](consumer-smoke.md). A synthetic platform object or an
offline APK/ABI check is not a physical test.

The host inventory exposes version floors for device-protected Context,
private preference listeners, the calibrated magnetic queue, system font
enumeration, gallery publication and the published-image chooser, the
native-window preallocation hint, animation metadata, committed Back and
predictive Back. These rows deliberately require a runtime check after
the version floor. The CLI does not attach to a device, inspect storage
unlock state, measure frame latency or verify a physical feature.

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

The Android emulator workflow runs the JNI header layout and signature
checks on all four ABIs. To reproduce just that check locally:
`ANDROID_NDK_HOME=/path/to/ndk sh tools/validation/check-ndk-jni-layout.sh`
checks slot offsets and prototypes with the NDK's compiler and header on
Android arm64, armv7, x86, and x86_64. This passed with NDK r27c.
A separate Linux OpenJDK 21 `-Xcheck:jni` probe reached both Rust calls and
returned a JNI version and a clear exception flag. This is host JVM
interoperability evidence, not an Android run. The script is verification
only; no C code is compiled into the bridge or sample APK.

### Scoped references and registration

Run `sh tools/validation/check-host-jni.sh` with Rust and a Linux JDK. The
test uses CheckJNI and verifies class lookup, 1,024 scoped local/global
reference pairs, direct native registration and actual JVM-to-Rust calls,
and exception propagation across a native call. It does not exercise
Android ART or DEX loading. The Java fixture is validation-only.

The [JNI specification](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html)
defines table indices and which cleanup calls are valid during an exception.
[Android's JNI notes](https://developer.android.com/ndk/guides/jni-tips)
explain why FindClass cannot substitute for the explicit app loader on an
attached native thread. Compared with [jni-rs](https://github.com/jni-rs/jni-rs)
and its VM-aware global references, these first guards borrow the current
environment to keep teardown explicit without implicit thread attachment.
They are not yet suitable as a process-wide cache.

### Explicit class loader

The direct API accepts a caller-owned JNI reference to an existing
ClassLoader. It uses the public virtual
[ClassLoader.loadClass](https://docs.oracle.com/en/java/javase/25/docs/api/java.base/java/lang/ClassLoader.html#loadClass(java.lang.String))
method, then checks the defining loader using JNI object identity. The
OpenJDK fixture checks that exact loader succeeds, parent delegation and
bootstrap classes are rejected, and missing-class exceptions propagate.
This lookup path is used by the direct InMemoryDexClassLoader constructor.

### Java-owned DEX payload staging

The direct bridge builds a Java byte array with a single copy from Rust
and wraps it with [ByteBuffer.wrap](https://docs.oracle.com/en/java/javase/25/docs/api/java.base/java/nio/ByteBuffer.html#wrap(byte%5B%5D)).
This keeps the payload alive independently of the Rust source and avoids a
borrowed direct-buffer lifetime. The Linux JVM test verifies bytes after the
source is dropped, including the high bit, the buffer bounds and empty data.
This is the input for the eventual
[Android API 26+ loader](https://developer.android.com/reference/dalvik/system/InMemoryDexClassLoader);
the direct bridge invokes that constructor and retains all local references
through class lookup. The desktop JVM test exercises the same JNI
constructor path with a test ClassLoader, including a thrown constructor
exception. Android's actual DEX loading still requires a device check, even though the
example now targets the direct path.

### Scoped callback binding

`binding::bind_embedded` validates Rust binding metadata against the same
InterfaceSpec used to emit DEX. It loads the class and registers directly,
returning a frame-local class guard. Use `alloc_instance` only for classes
that can be allocated without a constructor, such as the stateless emitted
callbacks. Its borrowed raw handle must not outlive the guard. Do not cache
a scoped reference; an attachment-aware cache is still to be implemented.

### Java VM thread state

`Env::java_vm` borrows the VM and `Vm::with_current_env` queries it for
the calling thread (JNI 1.6). Per the [JNI invocation API](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/invocation.html),
JavaVM can be shared but JNIEnv belongs to the creating thread. This API
reports a detached thread without attaching it: host CheckJNI verifies both
states, using an actual Rust thread. `Vm::with_attached_env` reuses Java-owned attachments and scopes new ones.
The host test verifies detach after normal completion and Java exceptions,
and verifies nested calls do not detach the outer scope. A Java exception
from a newly attached worker with no Java caller is cleared and reported
as an error at scope exit, unlike an exception on a borrowed caller.

### Device API-level query

`Env::android_api_level` reads the device’s
[Build.VERSION.SDK_INT](https://developer.android.com/reference/android/os/Build.VERSION#SDK_INT)
via an exact JNI static int lookup. It does not report the app's target SDK
or guarantee optional device features. The desktop fixture exercises the
underlying static int lookup, including an exact-type failure; Android
wrapper use on ART is separate.

For comparison, [jni-rs 0.22.5 Env::get_static_field](https://docs.rs/jni/0.22.5/jni/struct.Env.html#method.get_static_field)
dispatches according to a general Java field signature and returns a general
value. LutinRS's initial wrapper uses the constant descriptor I and returns
an i32 directly. No device latency comparison is claimed.

### Intent parameters

`Env::activity_intent` borrows an Activity's Intent in the current JNI frame.
`ActivityIntent::int_extra` preserves Android's integer default and
`string_extra` separates absence from an empty string. Unicode keys and
values cross JNI as exact UTF-16, including supplementary characters and
embedded NULs. Invalid UTF-16 is reported and Java exceptions are preserved.

Reference: [Android Intent getters](https://developer.android.com/reference/android/content/Intent#getStringExtra(java.lang.String))
and [JNI string functions](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html#string-operations).
The host JVM fixture checks the underlying method calls independently of
Android. The emulator launches the sample with explicit integer and text
extras and verifies both the read and the UI-thread callback without
printing the parameters themselves.

The first implementation uses the JNI UTF-16 path instead of JNI modified
UTF-8 conversion (compare jni-rs 0.22.5's JString constructors and accessors
in `src/objects/jstring.rs`). This keeps Java string units explicit without
borrowing VM string storage across calls. No performance comparison is implied.

### App-private directories

`Env::app_files_dir` and `Env::app_cache_dir` query the Android Context
directly and return owned Rust paths, without keeping JNI references or
guessing a sibling cache directory. Call with the Context whose storage
you intend to use. Treat returned paths as current, not persistent
identifiers; Android may evict cache files. No storage permission or
external path is involved.

The implementation follows [Android Context directory contracts](https://developer.android.com/reference/android/content/Context#getFilesDir()).
[AOSP Android 15 NativeActivity](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/NativeActivity.java#L165-L173)
passes `getFilesDir()` to native code, and
[android-activity 0.6.2](https://github.com/rust-mobile/android-activity/blob/v0.6.2/android-activity/src/native_activity/mod.rs#L517-L525)
exposes that path independently. The emulator checks equality against that
value and exclusively creates/removes a disposable cache probe, without
logging the paths. [Tauri 2.12.0](https://github.com/tauri-apps/tauri/blob/tauri-v2.12.0/crates/tauri/mobile/android/src/main/java/app/tauri/PathPlugin.kt#L102-L105)
also takes the app cache's absolute path from the Activity; LutinRS uses
direct JNI instead of a plugin dispatch layer.

### Context metadata and storage scope

The additional directory getters call `Context.getNoBackupFilesDir` (API
21), `getCodeCacheDir` (API 21) and `getDataDir` (API 24). All are within
our API 26 minimum. `app_package_name` returns the supplied Context's
package rather than inferring it from a process or path. No external
storage permission is necessary. Use no-backup storage for app data that
must not participate in Android's automatic backup; generated code cache
may be evicted on upgrades. Data roots can depend on storage protection.
The library does not assume directory names, parent paths or a particular
storage mode; only the demo checks its default Context layout.

Source review: [Context](https://developer.android.com/reference/android/content/Context)
and [AOSP Android 15 ContextImpl](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/ContextImpl.java)
use distinct private-directory initialization and credential/device-protected
roots. The same existing JNI call signatures and scoped references are
reused without a new runtime dependency. Host fixtures cover the direct
getter path; the Android smoke checks the package against the manifest and
all four distinct subdirectories against the actual data root.

[AndroidX ContextCompat, ce4a69f](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/content/ContextCompat.java)
also delegates no-backup/code-cache paths to Context and gates getDataDir
at API 24; the LutinRS API 26 floor makes a legacy fallback unnecessary.

### Warm-resume acceptance

The example now logs a process-local Activity instance sequence and whether a
resume reused its submitted callback. The emulator backgrounds the first
cold-start instance with Home, waits for its Pause, and brings it back with
single-top launch. It requires the same process and instance, a fresh resume
marker, and exactly one main-thread callback. This validates only warm resume;
recreation with a new instance in the same process remains a separate gate.
See [Android lifecycle](https://developer.android.com/guide/components/activities/activity-lifecycle)
and [android-activity v0.6.2 MainEvent](https://github.com/rust-mobile/android-activity/blob/v0.6.2/android-activity/src/lib.rs).

### Intent action, data and explicit MIME type

The frame-local Intent now exposes its optional action, data URI string and
explicit MIME type. It does not open, resolve, or trust that data. Missing
values remain None; strict UTF-16 and pending-exception behavior are shared
with the earlier getters. Calls resolve their exact method descriptor on
demand, so existing integer and string-extra callers need no extra lookup.
The host fixture covers empty, missing, Unicode/NUL, malformed UTF-16 and
thrown exceptions; the emulator verifies controlled action, URI and MIME
fixtures passed at launch.

[AOSP Android 15 Intent](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/content/Intent.java)
returns the action, string form of data, and explicit type as nullable strings.
[Tauri deep-link plugin febf057](https://github.com/tauri-apps/plugins-workspace/blob/febf057dbf4d5c8ee5e76f650b3a8d1bc633ff74/plugins/deep-link/android/src/main/java/DeepLinkPlugin.kt)
reads the action before interpreting non-null data, and handles new Intents
separately. The bridge returns metadata only; app policy remains with its caller.

### Typed boolean and long extras

The direct Intent wrapper also supports exact Java boolean and signed 64-bit
long values with Android-supplied defaults, and a separate presence query.
No string conversion or narrowing is used. A present null or false value is
not equivalent to a missing key. The method IDs are resolved only on demand,
and Java exceptions remain pending. The new typed JNI slots are checked
against the NDK header by the existing four-ABI verification script.

References: [JNI method A variants and table indices](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html)
and [AOSP Android 15 Intent](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/content/Intent.java),
where both primitive getters delegate to Bundle's typed/default behavior.
The [jni-rs 0.22.5 Env API](https://docs.rs/jni/0.22.5/jni/struct.Env.html)
offers generalized signature dispatch; this wrapper stays with fixed
descriptors and native primitive return types. No latency claim is made.

### Activity replacement acceptance

The emulator separately launches the same disposable demo as a new task
root with CLEAR_TASK + NEW_TASK, after the second cold launch. The gate
requires the same Linux PID, destruction of the first instance, creation
of the second instance, and two unique main-thread callbacks with both
sets of app-context and Intent verification markers. This intentionally
does not claim configuration-change recreation; it establishes the distinct
same-process replacement case needed before reference-caching work.
[Android's task flags](https://developer.android.com/reference/android/content/Intent#FLAG_ACTIVITY_CLEAR_TASK)
define that old Activities finish and a new root starts; process continuity
is checked rather than assumed. [android-activity 0.6.2 native glue](https://github.com/rust-mobile/android-activity/blob/v0.6.2/android-activity/src/native_activity/glue.rs)
finishes/stops its per-Activity native thread after android_main returns.

### Retained VM-owned class references

A caller-owned `Vm` can retain one class using `keep_class`. The new guard
stores no producer JNIEnv and borrows the VM owner. On another attached
thread `local` checks VM identity and creates an independently scoped
JNI local reference. Explicit `close` reports VM/attachment errors, while
Drop is best effort. Deletion takes ownership before calling JNI so a
subsequent detach error cannot cause double deletion. On a Java-owned
thread cleanup preserves a pending exception; detached-thread cleanup
temporarily attaches, which is intentionally not a hot-path operation.
Retaining classes can retain their defining loaders, so consumers should
own a bounded cache and explicitly release it.

[Jni-rs 0.22.5 Global references](https://docs.rs/jni/0.22.5/jni/refs/struct.Global.html)
likewise permit global references across threads and warn about attachment
cost during Drop. LutinRS instead ties a guard to the supplied VM owner
rather than a singleton and produces local frame guards for operations.
See the [JNI function specification](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html)
for NewGlobalRef, NewLocalRef and DeleteGlobalRef. The host JVM test
creates a reference on an attachment, detaches that producer, exercises
independent consumers, and releases references from a detached thread.
This does not implement a process-global class-loader cache by itself.

The explicit emulator smoke now retains the generated Runnable class after
dropping its original local class reference, attaches a Rust worker,
creates and drops a stateless instance there, and then uses a fresh local
reference after the retained global has been closed. The diagnostic retention path is enabled for controlled smoke extras and
the disposable cloud launcher, not an ordinary NativeActivity launch. Its marker is required per verified Activity.

### Explicit retained binding reuse

`binding::bind_retained` creates one callback registration owned by a
caller-supplied VM owner. `local_for_parent` returns a fresh local class
without a second DEX copy, loader construction or RegisterNatives.
It checks the actual parent of the class's defining loader with JNI object
identity, not raw handle equality. Other parents are cache misses; a
bootstrap-defined class is not a match. The caller chooses a bounded owner
and may close it; reachable callback instances still require valid code.
No application-wide static loader or implicit cross-Activity reference is
introduced. The demo's controlled smoke checks same-parent reuse, null
parent rejection, and successful subsequent submission.

[Android InMemoryDexClassLoader](https://developer.android.com/reference/dalvik/system/InMemoryDexClassLoader)
accepts a parent in its public constructor. [ClassLoader.getParent](https://docs.oracle.com/en/java/javase/25/docs/api/java.base/java/lang/ClassLoader.html#getParent())
may return null and may throw. The host JVM confirms actual app-loader
parent identity, a different loader, and platform/bootstrap distinctions.
No throughput or latency estimate is asserted.

### App-local manifest receiver

The disposable cloud APK now includes a generated NativeActivity subclass
and a second DEX with an ordinary BroadcastReceiver subclass. Its manifest
has a single receiver with exported=false, no declared permissions. The demo
recognizes its own cloud launcher via Object.getClass / Class.getName and
requests an explicit broadcast to its own fixed receiver class using
Context.sendBroadcast. The library helper checks that the class name is
inside the supplied app's package and constructs the explicit component;
it neither routes to arbitrary external apps nor changes permissions.
The result is enqueue success, not delivery. The Rust receiver callback
does not inspect incoming data.

Android's [receiver manifest contract](https://developer.android.com/guide/topics/manifest/receiver-element)
limits a non-exported receiver to eligible same-app/system/same-UID
senders. [AOSP Android 15 Intent.setClassName](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/content/Intent.java)
constructs ComponentName from the supplied Context and name. The packaging
test checks both DEX files, the launcher, exported=false, no permissions,
signature, alignment, and native ARM64 callback symbol. The emulator must
separately observe exactly one Rust main-thread receiver callback per
Activity instance; a repeated warm resume must not send another.

### Localized Context resources

`app_string_resource` returns the current localized plain text,
`app_color_resource` preserves Android's themed ARGB bits, and
`app_dimension_pixels` takes Android's density-aware rounded pixel
size directly. All operate on the provided Context, not on global
configuration guesses; invalid resource exceptions remain pending. The
implementation follows [AOSP Android 15 Context.getString/getColor](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/content/Context.java),
which resolves the resource and theme, and [Resources.getDimensionPixelSize](https://developer.android.com/reference/android/content/res/Resources#getDimensionPixelSize(int)).
[AndroidX ContextCompat](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/content/ContextCompat.java)
also delegates color lookup to the Context; the API 26 floor avoids legacy
fallbacks. The host fixture checks exact Unicode, empty string, ARGB bits,
signed pixel sizes and exceptions. The Android smoke uses actual public
android.R resource IDs and checks nonempty text, transparent color and
positive icon size without logging localized data.

### App-private SharedPreferences

`Env::app_preferences` opens a named file in MODE_PRIVATE only. The
frame-local reader has lazy, per-interface method IDs and typed string,
int, long, boolean and presence queries. The editor stages writes/removals
and consumes itself on explicit apply (asynchronous disk write) or commit
(synchronous disk result). Dropping an editor never applies it. Java
exceptions such as ClassCastException remain pending. This is app-private
ordinary settings storage, not a credential vault or multi-process
coordination mechanism. Avoid commit on the UI thread and avoid using
apply for a per-frame write loop.

[Android SharedPreferences](https://developer.android.com/reference/android/content/SharedPreferences)
and [Editor](https://developer.android.com/reference/android/content/SharedPreferences.Editor)
define the defaults, type mismatches, and commit/apply contracts.
[AndroidX Core's preference edit helper](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/content/SharedPreferences.kt)
also explicitly chooses between apply and commit; the Rust editor preserves
the commit result rather than discarding it.

The host CheckJNI test compiles small ABI-compatible Java stubs into a
temporary classpath and tests every exact JNI declaration and ownership path.
Those stubs do not emulate Android disk/lifecycle behavior. The controlled
Android smoke uses only a named disposable file and known synthetic keys,
tests defaults, abandoned edits, visibility, wrong type exception and
synchronous cleanup on the native worker. No existing app preference file
is opened.

### Own-app version and target SDK

`Env::app_info` retrieves only the supplied Context's package metadata
with zero flags. It returns an owned package name, nullable version name,
signed 64-bit version code and target SDK, distinct from the device SDK.
The wrapper uses the legacy versionCode field on API 26/27 and
getLongVersionCode (API 28+) otherwise. It does not enumerate packages,
request package visibility permissions, or resolve signatures.
The three exact instance-field ABI slots are checked on all four NDK ABIs.

[PackageInfo](https://developer.android.com/reference/android/content/pm/PackageInfo)
documents the nullable versionName and the API 28 long method.
[AndroidX PackageInfoCompat](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/content/pm/PackageInfoCompat.java)
makes the same API-gated long/legacy distinction. The host test uses
versioned ABI stubs at API 26 and 35 (no Android runtime implication).
The controlled cloud APK verifies exactly its own manifest version name,
code, package, and target SDK; callers receive metadata, not policy.

### Resource density and SP conversion

`Env::app_resource_metrics` returns current resource density, DPI and
pixel dimensions as a small Rust snapshot; these are not necessarily the
Activity's window bounds and are not atomic across configuration changes.
`ResourceMetrics::dp_to_px` converts the linear DIP factor locally,
avoiding a JNI call per value. `app_sp_to_px` delegates to Android
TypedValue.applyDimension so Android 14+ nonlinear font scaling remains
correct rather than approximating it with deprecated scaledDensity.
[AndroidX TypedValueCompat](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/util/TypedValueCompat.java)
uses that framework conversion for both DIP/SP;
[DisplayMetrics](https://developer.android.com/reference/android/util/DisplayMetrics)
documents its density and deprecated scaledDensity. The host CheckJNI
fixture returns a distinctive SP result to verify exact delegation,
and the Android smoke checks valid current metrics on the test Context.

### Minimum API acceptance

In addition to the normal Android 35 x86-64 smoke, a one-off API 26
Google APIs x86-64 emulator compatibility job was exercised. Both images are listed in
Google's official SDK image repository. The test reads the guest's
ro.build.version.sdk and refuses a wrong API before installing the APK.
Use the exact same packaged app and JNI smoke across both APIs; API 26
exercises the minSdk class loader and legacy PackageInfo int path on real ART.
API 26 passed the complete smoke at the compatibility milestone. Per the
owner's direction, routine PR tests return to API 35; API 26 is available
on demand through the workflow input, not allocated on every commit.

### Per-Context locale and UI configuration

The direct configuration snapshot reads ordered BCP-47 language tags,
orientation, night mode, layout direction, resource screen dimensions
in dp, and font-scale metadata from the supplied Context. It does not
change system locale/theme or infer window size from resource dimensions.
The night-mode mask excludes unrelated UI-mode bits. Unknown enum values
are preserved; SP conversion still uses TypedValue rather than this
font-scale value. Refresh when the app receives a configuration change.
[AndroidX ConfigurationCompat](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/os/ConfigurationCompat.java)
uses the Android LocaleList API at API 24+, already below our API 26
minimum; see also [Configuration](https://developer.android.com/reference/android/content/res/Configuration).
Host ABI checks verify tag ordering and masked modes; the Android smoke
checks a valid actual resource configuration without logging locale values.

### Main-thread proof and ordinary Activity controls

`Env::android_main_thread` returns a guard only when Android's main
Looper reports the current thread. The guard borrows the thread-affine Env;
it is not transferable to another thread. A worker cannot fabricate it.
On a live app-owned Activity the guard supports title read/write, finishing
and destroyed state, explicit finish and move-task-to-back requests, and
requested orientation read/write. These are app-local Android operations,
not a promise that asynchronous lifecycle changes have completed. No
implicit dispatch, external Activity control or global Activity cache.

[AOSP Android 8 Looper](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-8.0.0_r1/core/java/android/os/Looper.java)
implements isCurrentThread with native Java thread identity, like
[AndroidX DefaultTaskExecutor](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/arch/core/core-runtime/src/main/java/androidx/arch/core/executor/DefaultTaskExecutor.java).
The host ABI stub tests the exact UI methods, including the worker rejection;
only the guard itself is exercised in the Android callback/worker smoke.
Lifecycle mutation tests on the host stub do not establish real Android
Activity behavior.

### App-local UI conveniences

The verified main-thread guard can request a standard text Toast, modify
only this Activity window's KEEP_SCREEN_ON flag, and request a common
decor-View haptic effect. Toast delivery/timing and haptic success remain
Android decisions; no background notification, wake-lock, privileged
flag, global user setting override, or external app interaction.
[Android Toast](https://developer.android.com/reference/android/widget/Toast),
[WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON](https://developer.android.com/reference/android/view/WindowManager.LayoutParams#FLAG_KEEP_SCREEN_ON)
and [View.performHapticFeedback](https://developer.android.com/reference/android/view/View#performHapticFeedback(int))
define those contracts. Verification-only host stubs confirm exact JNI
signatures, Unicode text, preserving unrelated window flags, and returning
the platform boolean. The current Android smoke validates the main-thread
guard, not real user-visible Toast/haptic output.

### Direct NDK APK assets

On Android, `Env::app_assets` calls the platform's AAssetManager_fromJava
and keeps the Java AssetManager reference in the JNI frame. Opened assets
and directory iterators borrow that guard and close on Drop. The asset
implements Rust Read and 64-bit Seek without a whole-file buffer; the
default access hint is streaming. Directory names are copied before the
NDK iterator advances. Relative asset paths are required: this is APK
asset access, not arbitrary filesystem or content-provider access.

The installed [NDK asset API](https://developer.android.com/ndk/reference/group/asset)
and asset_manager_jni.h explicitly require retention of the Java object.
[ndk 0.9.0's asset module](https://docs.rs/crate/ndk/0.9.0/source/src/asset.rs)
also provides streaming reads/seek and scoped native close; LutinRS
directly binds libandroid and ties child handles to the Java-scoped owner
instead of exposing a free-standing native pointer. The demo and standalone
starter contain one public fixture asset, and the generated cloud packaging
retains it exactly. The Android smoke checks partial read, seek, full
contents, and root-directory enumeration.

### App permission state and standard consent requests

The direct API checks only the app Context's own permission state and exposes
Activity's rationale recommendation. For explicit app actions, a verified
main-thread guard can pass a validated array of distinct permission names
to Android's standard requestPermissions. Android decides based on manifest
declarations, runtime policy and the user's decision. A return from the
request does not grant or prove permission; callers handle their Activity
result or recheck the permission before accessing protected APIs. No
silent grants, setting overrides, cross-app permission checks or permission
bypasses. See [Android permission workflow](https://developer.android.com/training/permissions/requesting)
and [AndroidX ActivityCompat](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/app/ActivityCompat.java)
for the normal framework request and input validation contract.

The host CheckJNI fixture checks exact String-array JNI calls, validation,
permissions results and request delivery to a verification-only Activity
stub, without real prompts. The disposable Android demo checks only the
absence of its own undeclared INTERNET permission. It does not request any
permission or read protected user data.

### App-specific external paths

The library also returns primary app-specific external files/cache paths
and all current external volume paths. These are nullable rather than
invented or assumed to be writable; plural getters preserve framework
ordering and null entries. No shared storage root, media database query
or broad storage permission is involved. The getters can request that
Android provide the app's directories, but the library does not enumerate
or open their contents. Paths can change when volumes are removed.

[Android app-specific storage](https://developer.android.com/training/data-storage/app-specific)
documents the app-scoped external directories and availability caution.
[AndroidX ContextCompat](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/content/ContextCompat.java)
delegates its multiple-volume helpers directly to Context. The host ABI
fixture checks actual JNI File[] length and element calls, a missing
primary cache, and mixed present/null secondary volume entries. Android
smoke calls only the app's own path getters; no files are read or written.

### Explicit app copy and paste

The main-thread guard exposes normal plain-text clipboard operations for
explicit user copy/paste actions in a foreground app. Android decides
clipboard access; missing/inaccessible clips and non-text first items map
to None. This code never installs a listener or polls the clipboard.
It uses ClipData.Item.getText, not coerceToText (which can dereference a
URI or convert non-text content). No provider resolution, hidden
background reads, logging or external delivery of clipboard contents.

[Android copy/paste guide](https://developer.android.com/develop/ui/views/touch-and-input/copy-paste)
and [ClipData.Item](https://developer.android.com/reference/android/content/ClipData.Item)
distinguish explicit plain-text retrieval from coercion of other types.
Host CheckJNI verifies the actual method declarations against an in-memory
clipboard ABI stub, including empty and non-text items and Unicode; the
test never touches an OS clipboard. Real Android user-initiated UI
acceptance remains separate.

### Image paste offer without reading clipboard content

On API 26+, `MainThread::clipboard_image_offer` is a foreground UI
query, not a paste. It requests only
[`getPrimaryClipDescription`](https://developer.android.com/reference/android/content/ClipboardManager#getPrimaryClipDescription()),
asks the platform to match `image/*`, and returns the
[description's wall-clock copy time](https://developer.android.com/reference/android/content/ClipDescription#getTimestamp())
when positive. Android may return no description when the app lacks focus.
That case, no clip, and a MIME mismatch are not reported as distinct
clipboard states. Implementation behavior was cross-checked against
[Android 15 AOSP ClipDescription](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/content/ClipDescription.java).

The offer neither reads a clip item nor proves that one can be pasted.
Do not treat the timestamp as identity or authorization to read content.
No polling, listeners, payload reads, or provider access are performed.
The host fixture's payload getter fails if called during the metadata
query. The fixture covers null, MIME mismatch, zero, a timestamp above
32 bits, and propagation of the original Java exception. It does not
touch an OS clipboard. The opt-in Android API 35 test runs only on the
disposable CI emulator with its fixture Activity focused. It refuses an
existing clipboard description, writes only synthetic test data, and tests
the image description, non-image refusal and cleanup without reading a
payload, opening a provider or using a personal device.

A later, explicit paste may call `MainThread::paste_image_content_uri`.
It gets one current clip and then checks `image/*` on that clip's own
[description](https://developer.android.com/reference/android/content/ClipData#getDescription()).
A different or missing copy time for a previously known time returns
`ChangedSinceOffer` before reading any item. Time equality still proves
nothing about identity. The API reads only the first
[item URI](https://developer.android.com/reference/android/content/ClipData.Item#getUri()),
accepts only bounded `content://` text with a nonempty authority, and does
not open it, verify image bytes, or persist permissions. Android, not
LutinRS, controls any access to that URI. This is separate from the
metadata-only offer; consent to show an offer is not consent to paste.
Host CheckJNI tests the same-clip metadata check and the item-access trap,
including MIME mismatch, stale or missing timestamps, missing or invalid
URI, and oversize refusal. No actual provider is opened.

### Explicit app-owned Intent construction

Typed string, integer, long and boolean extras and a custom action can
be placed on an explicit component in the current app. A scoped read
view and app-local broadcast dispatch share the same JNI ownership
rules; starting an app-owned Activity additionally requires the main
Looper guard. External package names, implicit dispatch and permission
grant flags are not supported.

The [Android Intent reference](https://developer.android.com/reference/android/content/Intent)
and [Android 15 source](https://android.googlesource.com/platform/frameworks/base/+/android-15.0.0_r1/core/java/android/content/Intent.java)
describe the Context-based setClassName overload and primitive extra
overloads. The [Context reference](https://developer.android.com/reference/android/content/Context)
defines broadcast delivery and Activity launch. Host CheckJNI checks
the exact argument ABI and in-memory round trips; the disposable Android
smoke receiver checks only fixed synthetic extras addressed to itself.
Activity launching is covered only by the host fixture until device
acceptance.

### Fractional values in typed data

Intent float/double payloads use JNI CallFloatMethodA and
CallDoubleMethodA directly, and private preferences expose float reads
and writes (Android preferences do not have a double overload).
[AOSP SharedPreferencesImpl, Android 15](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/SharedPreferencesImpl.java)
reads typed Float values under its normal lock and applies the supplied
fallback only when absent; the bridge does not coerce another value type.
The Intent platform reference specifies separate float/double defaults.
NDK header assertions check both slots and signatures; host CheckJNI
checks exact fractional values, signed zero, infinity and missing defaults.
The Android fixture sends known fractional values to its own receiver
and exercises float preferences in its isolated file.

Byte-array Intent extras use the exact [JNI array region functions](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html#getprimitivetypearrayregion-routines).
The bounded read checks the array length before fallible Rust allocation,
distinguishes None from an empty array, and does not deserialize arbitrary
objects. Writes copy into JVM-owned memory; Android's IPC size limit still
applies. The verification-only JVM fixture covers all byte bit patterns at
the signed-byte boundary, missing/wrong-type values, empty arrays and a
caller limit smaller than the array. The Android sample sends only a
fixed four-byte fixture inside the app.

### App memory sizing and pressure

`Env::app_memory_info` returns Android's normal ActivityManager heap
size classes, low-RAM classification and a snapshot of coarse memory
pressure: available/total bytes, low-memory threshold and low-memory
flag. The limits are advisory Java heap classes and must not be treated
as Rust allocation limits. It neither enumerates processes nor monitors
other apps, and does not register a background component.

[ActivityManager](https://developer.android.com/reference/android/app/ActivityManager)
and [MemoryInfo](https://developer.android.com/reference/android/app/ActivityManager.MemoryInfo)
define these units and output fields. The
[Android 15 implementation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/ActivityManager.java)
exposes the memory classes and fills a caller-owned MemoryInfo object.
Host CheckJNI checks exact field widths, including an 8 GiB synthetic total;
the four NDK ABI layout checks include boolean and long field getters.
The emulator fixture checks that the platform provides sizing hints
without logging actual memory values.

### Power and thermal workload hints

`Env::app_power_info` reads normal Android battery saver mode and the
coarse thermal throttling status (API 29 and up). Unknown future status
values remain explicit; absence on an older API is distinct from no
throttling. It never requests an exemption, wakelock, device control or
background monitoring. An application can reduce its workload using these
hints rather than overriding Android's policies.

[PowerManager](https://developer.android.com/reference/android/os/PowerManager)
and the [Android 15 implementation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/os/PowerManager.java)
specify the exact boolean and integer getters. CheckJNI uses a synthetic
PowerManager stub, and the emulator checks presence of the documented
modern status without logging real device values.

### Additional ordinary array payloads

The same Intent API supports bounded int[], long[] and String[] read and
write operations. The primitive region calls preserve the entire 32/64-bit
signed range. String reads preserve nullable entries, empty text,
supplementary Unicode and absent arrays, and check both element count and
aggregate UTF-16 units before decoding. Each Java string local reference
is released before the next item. The caller chooses an appropriate cap;
these are small app-local IPC values, not bulk-transfer channels.

The [Android Intent reference](https://developer.android.com/reference/android/content/Intent)
documents the typed array overloads. JNI region and object-array functions
are taken from the official JNI contract and checked against the NDK.
CheckJNI fixtures cover signed extrema, a short caller limit, absent and
empty arrays, null string entries and Unicode surrogate-pair counts.
The Android app-local receiver checks fixed synthetic payloads.

### Window insets and keyboard requests

MainThread reads its own Activity root window's system bar, display cutout
and IME insets in physical pixels, plus IME visibility. On API 30+ it can
submit an explicit show/hide IME request for that same app window. Missing
root insets or controller are distinct from a visible keyboard. A successful
request does not imply actual visibility; the app remains responsible for
editor focus and lifecycle. Earlier APIs return unavailable rather than
making an unrelated fallback call. No input contents, input interception,
screen observation or other-app window controls are involved.

See [WindowInsetsController](https://developer.android.com/reference/android/view/WindowInsetsController),
[WindowInsets.Type](https://developer.android.com/reference/android/view/WindowInsets.Type),
and [AndroidX SoftwareKeyboardControllerCompat](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/view/SoftwareKeyboardControllerCompat.java).
The standard modern implementation uses the IME type mask and controller;
we resolve the documented static type getters directly. CheckJNI verifies
distinct masks, all four edge fields, nullable attachment/controller,
and request dispatch with verification-only stubs. Real keyboard/layout
behavior requires an interactive Activity acceptance test and is not
claimed by the empty smoke demo.

### Default network availability (not network discovery)

`Env::app_connectivity` first checks only the app's own ACCESS_NETWORK_STATE
permission. It returns permission unavailable, no active default network,
capabilities temporarily unavailable, or the snapshot of INTERNET,
VALIDATED and NOT_METERED flags. These are Android's current hints and do
not establish that an arbitrary host can be reached. No connection,
network enumeration, addresses, SSIDs, transport identifiers, active
probe or background monitoring occurs.

The [Android network state guide](https://developer.android.com/develop/connectivity/network-ops/reading-network-state)
and [ConnectivityManager](https://developer.android.com/reference/android/net/ConnectivityManager)
and [NetworkCapabilities](https://developer.android.com/reference/android/net/NetworkCapabilities)
define the nullable snapshot and the capability flags. The host fixture
simulates all four states with no real network activity; the disposable
Android APK has no network-state permission and checks only that the
permission-unavailable result is returned.

### Private preference string sets

SharedPreferences now supports all of its ordinary scalar value types
and string-set snapshots. Missing and empty sets remain distinct. Reads
copy a bounded String[] into Rust in deterministic sorted order without
mutating the Android-owned Set. Writes stage a Java HashSet, eliminate
duplicate entries, and still require an explicit apply/commit.
[AOSP SharedPreferencesImpl](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/SharedPreferencesImpl.java)
and the [SharedPreferences contract](https://developer.android.com/reference/android/content/SharedPreferences)
specify that callers must not modify returned sets. The JNI read uses
the ordinary typed Set.toArray contract, with a size cap before conversion
and another cap on the resulting array. The fixture verifies duplicates,
Unicode, missing/empty cases, and both size limits. The Android test uses
only its isolated preference file.

### App-owned local notifications

The main-thread guard can query the app's ordinary notification policy,
ensure a named channel with a normal initial importance, submit a simple
text notification with an app-owned resource icon, and cancel that app's
individual ID. Android's POST_NOTIFICATIONS permission is checked on
modern APIs, as is the user's app notification setting. The bridge does
not request permission implicitly, override channel settings or DND,
use full-screen notifications, access other notifications, install
listeners, or send anything externally. Content uses private lockscreen
visibility; actual display remains Android's decision.

[Android notification channels](https://developer.android.com/develop/ui/views/notifications/channels),
[notification permission](https://developer.android.com/develop/ui/views/notifications/notification-permission)
and [notification construction](https://developer.android.com/develop/ui/views/notifications/build-notification)
define the public channel/builder path. [AndroidX NotificationCompat](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/app/NotificationCompat.java)
uses the same normal platform contracts, while this API directly owns
the scoped Rust/JNI references. CheckJNI exercises the exact channel,
builder, manager and denied/disabled condition with synthetic app-local
stubs. No actual notifications are posted by automated Android smoke
tests; interactive user-visible behavior is not claimed.

### Check one app-private attachment provider

`Env::private_share_provider` checks manifest metadata for one bounded
authority in this app's package namespace. It uses the public
[PackageManager](https://developer.android.com/reference/android/content/pm/PackageManager#resolveContentProvider(java.lang.String,%20int))
query, requires the actual owner and exact authority alias, and distinguishes
disabled, exported, and missing
[URI grant declaration](https://developer.android.com/reference/android/content/pm/ProviderInfo#grantUriPermissions).
The enabled, non-exported, grant-capable shape follows the public
[AndroidX FileProvider manifest contract](https://developer.android.com/reference/androidx/core/content/FileProvider).
Readiness does not prove a particular path is shareable: there is no URI
access, grant, recipient, package scan, or chooser launch here. Providers
with other namespaces are outside this conservative preflight.
[`GET_URI_PERMISSION_PATTERNS`](https://developer.android.com/reference/android/content/pm/PackageManager#GET_URI_PERMISSION_PATTERNS)
exposes path-restricted grants separately rather than treating them as an
unrestricted provider. Host CheckJNI exercises metadata-only fixtures;
the API 35 fixture compares its two own providers, one with an exact path
grant and one with none, without opening either.

`Env::private_share_path` extends this preflight to a single bounded
attachment URI. It rejects query/fragment variants and foreign providers,
uses Android `Uri.getPath()` decoding, and tests only the provider's
returned `PatternMatcher` instances (up to 64). This follows the
[Android 15 URI grant path check](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/services/core/java/com/android/server/uri/UriGrantsManagerService.java#L1216-L1227)
without granting any permissions. A path match does not open the
provider, guarantee that a file exists, approve a recipient, or check
any of Android's later runtime policies. The disposable ART fixture
checks encoded and literal paths, a rejected neighbor, and zero opens.

### Inspect one incoming image share without opening content

For an App workflow from delivery through private quarantine, see the
[incoming image import guide](incoming-image-import.md).

`ActivityIntent::incoming_image_share` inspects only an already-delivered
single ACTION_SEND with an image MIME hint and explicit EXTRA_STREAM.
It follows AndroidX's API 34 typed-getter floor and independently checks
the returned Uri class. Older Android returns `UnsupportedPlatform`
without reading extras. Missing, present-invalid and over-budget streams
are separate results. URI text is capped at 4096 UTF-16 units and only
content URI shape is accepted. Sources:
[Android receive guide](https://developer.android.com/training/sharing/receive)
and [IntentCompat's typed getter contract](https://developer.android.com/reference/androidx/core/content/IntentCompat).

The result is untrusted metadata for the caller's own UI and policy.
No companion text, multi-share list, optional ClipData fallback,
provider I/O, grant changes, observer, exported component, or lifecycle
transition is added. An advertised URI is not verified image data and
does not prove access. The isolated JVM and API 35 fixtures construct
synthetic Intents without dispatch or provider resolution.

`ActivityIntent::incoming_image_shares` separately handles explicit
ACTION_SEND_MULTIPLE typed ArrayLists on API 34+. It rejects an empty,
oversized or partially invalid batch, checks every item type,
returns at most eight URI strings in their original order (including
duplicates), and enforces 4096 UTF-16 units per URI and 16,384 total.
It does not inspect any ClipData fallback, confirm grants, dispatch,
resolve a provider or open a file.

The API 35 fixtures also serialize synthetic single and ordered batch
Intents through Android Parcel, then exercise the typed getters on the
reconstructed objects. A wrong-type element produces no partial result;
the original Java decode exception, if thrown, is preserved. These
fixtures still do not deliver an Intent across applications.

A receiving app can separately opt in to a plain String caption with
`ActivityIntent::string_extra_bounded("android.intent.extra.TEXT", limit)`.
This generic helper checks Java UTF-16 length before copying, distinguishes
empty from missing/wrong type, and never coerces other extras. The image
stream decoders do not automatically read or log captions. Host and API
35 fixtures cover an exact multi-unit emoji boundary and zero budget.

`ActivityIntent::incoming_image_clip` is a separate opt-in metadata
fallback for image deliveries that omit EXTRA_STREAM entirely. A present
explicit value, even null or wrong, always blocks fallback. This avoids
choosing a different payload after an invalid explicit stream. It checks
one URI for SEND, at most eight for SEND_MULTIPLE, the same per-URI and
total UTF-16 limits, and returns no partial results. It does not coerce
ClipData text, follow item Intents, open providers, add grants, or dispatch.

An isolated two-UID fixture also delivers an actual activity result
with ACTION_SEND and one temporary READ URI grant. The receiving
Activity checks its own access before and during delivery, parses only
metadata, then a freshly started process verifies that access is gone
after the receiver stops. There is no provider open, persistent grant,
or routing via onNewIntent. This is activity-result delivery only,
not chooser selection or a warm-task share receiver test.

After an explicit app user selection, the optional
`stage_received_image_import_with_open_cancel` operation uses the
same bounded private staging pipeline as a picked document, but does
not treat incoming metadata as a persisted selection. It rejects the
Android main thread before opening anything, uses read-only resolver
access under the current grant and an open cancellation signal, and
returns an unpublished private stage. The app retains the receiving
Activity/grant while its worker runs. A provider read, local write,
or image validation is not covered by open cancellation; the caller
must decide if and when to publish the untrusted bytes.

A separate disposable two-UID fixture selects six synthetic bytes via
a fixed regular file. It rejects staging from the main thread, checks
that a two-byte budget publishes nothing, refuses signal reuse, and
verifies exact bytes only after explicit no-replace publication in the
worker's test directory. It does not claim the synthetic bytes form a
valid image or that real devices/production providers behave the same.

For a reliable FIFO, `stage_received_image_pipe_with_session` uses the
same private staging model with the app's one-shot provider-open and
pipe-read cancellation session. It bounds the wait for pipe readiness
after open; an admitted filesystem write can still block. The disposable
cross-UID fixture reads six synthetic bytes in this path, refuses data beyond
the byte budget without publication, verifies the reliable wrapper,
and publishes only on the app's explicit no-replace commit. This test
does not claim live provider cancellation or image decoding.

A second reliable-pipe fixture holds the writer open without sending
data. A zero readiness budget yields the typed timeout on the worker
and verifies that neither the target nor a private staging entry remains.
This is a post-open idle-read check, not a bound on resolver opening
or arbitrary writes and not a live cancellation test.

The app control thread may observe `resolver_open_finished()` before
cancelling pipe readiness. It only establishes that the resolver call
ended, not that it was successful or that reading is ready. A disposable
two-UID idle-pipe test waits for that transition, signals the existing
session, and verifies a typed read-cancellation result with no private
stage or published output. It does not claim to interrupt arbitrary
provider opens, regular-file reads, or a filesystem write in progress.

A separate reliable provider fixture writes only three synthetic bytes
and then closes its pipe with an error. The worker rejects the entire
result even though it is within the byte budget; neither the private
stage nor published target remains. This is an Android peer-status
check, not image validation.

### Explicit single attachment through Android's chooser

`MainThread::show_private_attachment_sharesheet` accepts a concrete MIME
type and one previously selected app-owned `content://` attachment.
It checks private provider/path metadata before building Android
[ACTION_SEND with EXTRA_STREAM](https://developer.android.com/training/sharing/send),
and includes that same URI as the grant carrier via
[`ClipData.newRawUri`](https://developer.android.com/reference/android/content/ClipData#newRawUri(java.lang.CharSequence,%20android.net.Uri)).
It uses only the read grant, with no prefix, persisted or write access,
and launches only the OS chooser during an explicit Share action. The
user chooses whether and where to share. No provider query or content
read is used to build the chooser; the caller supplies the MIME.
A host CheckJNI fixture checks both copies of the URI, exact flags,
rejection of malformed/foreign/path-mismatched input and no direct
destination. The disposable API 35 fixture also inspects Android's real
chooser and nested SEND Intent at the test Activity's start boundary.
It verifies both URI carriers, exact read flags, wrong-path refusal, and
zero provider opens. The fixture intercepts the launch itself, so there
is no chooser UI, dispatch, recipient, grant or delivered data.

### Explicit text sharing through Android's chooser

The main-thread helper can open the Android Sharesheet for an explicit
user Share action with caller-supplied plain text, using ACTION_SEND,
text/plain, EXTRA_TEXT and the public Intent.createChooser overload.
It never picks a target, sends a message, grants URI permissions, reads
another provider, or reports that sharing completed. Unlike app-local
explicit components, this separate helper always opens the OS chooser.

The [Android Sharesheet guide](https://developer.android.com/training/sharing/send)
and [Android 15 Intent implementation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/content/Intent.java)
define the normal chooser construction. The host fixture verifies its
nested text payload, absent target and exact JNI calls without opening a
real sharesheet. Interactive display and user selection remain untested.

The preference editor can also stage a clear of its one named app-private
file. Clear is deferred until apply/commit, and Android applies it before
puts from that same editor regardless of call order. The tests use only
dedicated disposable preference files and verify abandoned edits and
clear/put ordering against the existing application model.

### Main-thread frame callback and retained object identity

Frame scheduling uses Android's own Java Choreographer on the verified
main Looper. The caller provides an app-owned implementation of
FrameCallback.doFrame(long), generated from the same trusted Rust
declaration used for native registration. A post is one-shot; no
repeating frame loop or timing claim is implicit. Removal uses the
identical callback object and does not undo execution already underway.

`VmGlobalInstance` keeps an app-owned object reachable across JNI
attachments without storing a producer JNIEnv; callers explicitly close
the reference or let its guard clean up. Object identity is preserved,
but Android thread/lifecycle restrictions still apply. Release is not
cancellation. Class and instance guards share private VM-owned reference
cleanup instead of allowing a retained instance to masquerade as a class.
The direct object class-loader getter supports binding the next trusted
app declaration from inside a callback.

See [Choreographer](https://developer.android.com/reference/android/view/Choreographer),
[FrameCallback](https://developer.android.com/reference/android/view/Choreographer.FrameCallback)
and [AOSP Choreographer, Android 15](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/view/Choreographer.java).
The JVM fixture posts two app-local callback identities, retains and
duplicates the first across a worker attachment, removes it via the same
identity, and delivers the other exactly once with an exact 64-bit time.
The disposable Android demo separately generates an app-owned FrameCallback
DEX and checks once-per-Activity main-thread delivery. The standalone
consumer stays minimal and continues to build independently.

### App-owned Activity result flow and explicit document picker

An explicit app-local Intent may be launched for a caller-managed u16
request code. The callee can stage a result only when Android's
getCallingPackage identifies the same app package; a missing or foreign
caller is rejected without setting data. The result is not sent until the
app follows ordinary Activity lifecycle. The callback can borrow a nullable
Intent through the typed frame-scoped result view. The app owns request
tracking and forwarding its Activity result callback; no framework-specific
callback is silently overridden.

Separate Storage Access Framework helpers open the normal user-visible
single-file Open or Create Document picker with a MIME filter, and
optionally a simple suggested filename. The user chooses or dismisses it.
The matching returned result is classified as unrelated, canceled,
selected content URI or unsupported/missing URI. The picker/result helpers never open providers or access files automatically.
A separate read-only function can consume an opaque user-selected
document result with Android's current URI grant. Opening does not
persist a grant or accept arbitrary text or write permissions. A separate
opt-in [persisted READ flow](created-document-save.md#persist-read-access-to-an-explicitly-chosen-document)
covers one returned, user-selected single document: take, check after
process recreation, and explicitly release. It rejects offers with the
prefix flag and never asks Android for WRITE.

See [Activity result APIs](https://developer.android.com/reference/android/app/Activity)
and [Android's Storage Access Framework guide](https://developer.android.com/training/data-storage/shared/documents-files).
NativeActivity's [Android 15 source](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/NativeActivity.java)
is a starting point for the app-specific callback integration, not a
reason to replace another Activity framework's lifecycle. The JVM tests
exercise exact result dispatch, verified same-app caller restrictions,
request codes, nullable data, MIME and filename validation, and synthetic
picker results. The
[API 35 two-package fixture](https://github.com/Rosa-panda/lutinrs/actions/runs/51308990893/job/158502929462)
verifies persisted read before and after a client process restart and
denial after release. This does not cover interactive DocumentsUI,
device reboot, tree grants, persisted WRITE, or real user documents.


### Read-only selected document descriptor

An opaque SelectedDocument comes from the matching picker result decoder
or a verified record in Android's persisted READ grant list. The separate
read-only open routine requests "r" from Android's
ContentResolver and transfers the resulting ParcelFileDescriptor via
detachFd exactly once into Rust OwnedFd. The OS enforces URI access; no
permission persistence, raw path conversion, automatic transfer or write
occurs. A provider may return a pipe; callers must not assume seeking is
available. URI diagnostics are redacted by default; reading selected
contents remains an explicit application operation.

[ContentResolver](https://developer.android.com/reference/android/content/ContentResolver)
and [ParcelFileDescriptor](https://developer.android.com/reference/android/os/ParcelFileDescriptor)
document the open/detach ownership contract; [AOSP ParcelFileDescriptor](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/os/ParcelFileDescriptor.java)
and [Rust OwnedFd](https://doc.rust-lang.org/std/os/fd/struct.OwnedFd.html)
define the two sides of the transfer. The host ABI fixture passes a
disposable synthetic Unix descriptor through an in-memory resolver stub,
then reads the fixed fixture bytes and closes via Rust ownership. This
does not access any Android provider or real user-selected document.

### App window appearance and per-app language

The main-thread guard reads and changes only the app window's status and
navigation bar icon appearance, using an explicitly limited bit mask so
unrelated flags are preserved. It can request decor inset fitting, without
hiding status/navigation bars. Android 15+ edge-to-edge enforcement still
applies. These use the [Android WindowInsetsController](https://developer.android.com/reference/android/view/WindowInsetsController)
and [edge-to-edge guidance](https://developer.android.com/develop/ui/views/layout/edge-to-edge),
also followed by the [AndroidX compatibility implementation](https://github.com/androidx/androidx/blob/ce4a69f26b7a715e92d02c4e8885f6d55a3e77fd/core/core/src/main/java/androidx/core/view/WindowInsetsControllerCompat.java).
Host tests exercise partial updates and preservation of unrelated bits;
real device rendering is not asserted.

For API 33+, LocaleManager exposes only the application's own selected
locale list and explicit change request. An empty list restores following the system
rather than changing global device language. Input tags are checked
individually using Java's strict Locale.Builder, then LocaleList
canonicalizes them in the platform's preference order. A failed tag
does not modify the application selection. Android may recreate the
Activity after a change; earlier APIs report unavailable. The
[per-app language guide](https://developer.android.com/guide/topics/resources/app-languages)
and [Android 15 LocaleManager](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/LocaleManager.java)
define the app-specific scope. JVM tests verify duplicates, invalid tags,
reset, and absence without changing host or device language. The Android
demo only queries its own selected locale availability.

Per-app light/dark theme settings use only UiModeManager's
setApplicationNightMode on API31+. The preference persists for this app
and may cause Activity recreation; this helper is not a global mode
setter, follow-system reset or automatic sensor-based mode. API34+ also
offers the normal color-contrast value for accessible app rendering,
without observing user identity or changing system settings. See
[UiModeManager](https://developer.android.com/reference/android/app/UiModeManager)
and [Android 15's implementation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/UiModeManager.java).
Host ABI tests use a fake app manager; the Android smoke only queries
contrast and never changes theme or language.

### Runtime permission callback result decoding

The ordinary OS permission request API now has a bounded result decoder
for app callback request code, String[] permission names and int[] grant
results. Exact ordering is preserved and unknown result integers remain
explicit. Mismatched lengths/invalid names are rejected; an empty result
means no decision and cannot imply a grant. The caller still correlates
the request with its own OS consent flow and checks live permission before
any protected operation. This does not request, grant or bypass any
permission. The [runtime permissions guide](https://developer.android.com/training/permissions/requesting)
and [Activity result callback contract](https://developer.android.com/reference/android/app/Activity)
document the normal OS flow. Host CheckJNI verifies actual Java array ABI,
paired values, missing results, nulls and caller size bounds.
`borrow_platform_permission_results` preserves the full nonnegative Java
`int` request code, including for an empty completion. The original 16-bit
decoder retains its contract. The
[Android 15 Activity implementation](https://android.googlesource.com/platform/frameworks/base/+/android-15.0.0_r1/core/java/android/app/Activity.java)
checks for a negative code and forwards the supplied code; it does not
narrow it to 16 bits. CheckJNI exercises the largest Java code, negative
rejection, an empty completion, and mismatched arrays. This is an array
decoder test. The [API 35 instrumentation](../tools/validation/art/check-notification-ledger.sh)
reuses the disposable APK's pre-existing notification grant, requests the
already-granted permission from Rust and checks the full code in Android's
actual callback. A second private Activity in that same opt-in APK is
generated as DEX from [its manifest-class spec](../tools/lutinrs/specs/cloud-permission-activity.toml);
Android dispatches the public override directly to the Rust JNI export.
Only the instrumentation observer is Java. This does not retrofit the
framework's unmodified NativeActivity or implement a consent UI. See the
[AOSP DEX format](https://source.android.com/docs/core/runtime/dex-format).
The generated fixture also calls twice in one main-thread frame: Android
re-enters Rust with empty arrays for the second code before the call returns,
then completes the original code. Empty arrays require no JNI array copying
and never establish a grant. Register pending state first and do not hold
callback-needed locks across the request.
Neither fixture automates a prompt or verifies physical devices.

The [generated Activity recipe](native-activity-callback-recipe.md) describes
how to package the callback class for an app. The same opt-in generated
Activity also has a `singleTop` warm-intent path.
The test sends its own bridge-posted synthetic notification token, verifies
the callback's new extra against the Activity's still-original Intent,
then explicitly changes the Intent using the public Android
[Activity.setIntent](https://developer.android.com/reference/android/app/Activity#setIntent(android.content.Intent))
contract. The original retained Activity instance observes the update.
No notification-shade click, cold launch, caller attribution, or background
start behavior is claimed.

### Android clock domains

The bridge exposes a sequential snapshot of elapsedRealtimeNanos,
uptimeMillis and currentThreadTimeMillis (not wall time). Each is a
distinct time domain: elapsed realtime includes deep sleep, uptime
excludes it, and thread CPU time belongs only to the calling thread.
The [SystemClock contract](https://developer.android.com/reference/android/os/SystemClock)
and [Android 15 source](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/os/SystemClock.java)
describe the exact getters. JNI static long-call layout is checked
against NDK headers; a JVM stub verifies 64-bit results. The Android
fixture checks monotonicity within each domain, never reports frame
latency or throughput from these smoke readings.

### App display mode hints

A visual app Activity can query its own associated display (modern
API30+) for framework refresh rate, current mode refresh rate and mode
pixel dimensions, plus documented display rotation. The current mode
dimensions are not app content geometry; refresh settings are not
measured FPS. No display enumeration, identifiers or mode changes are
performed. The [Display reference](https://developer.android.com/reference/android/view/Display),
[Display.Mode reference](https://developer.android.com/reference/android/view/Display.Mode)
and [Android 15 Display source](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/view/Display.java)
document the descriptors and distinction. Host tests check two different
synthetic refresh values and physical dimensions; the emulator checks
only the associated display is usable.

### Main Looper Handler scheduling

An app-owned Handler is explicitly constructed with the main Looper,
including from an attached native worker. It can enqueue one app-owned
Runnable immediately or after a caller-supplied uptime delay, and remove
pending callbacks by the same Handler and Runnable identities. An
explicit retained Handler wraps the existing VM-owned instance guard so
a later JNI frame can cancel the exact original object. Closing a
reference is not cancellation; the caller controls lifecycle, does not
schedule an autonomous loop, and must not assume already executing
work can be stopped.

[Handler](https://developer.android.com/reference/android/os/Handler)
and [Android 15 Handler source](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/os/Handler.java)
define the public queue and identity behavior. Delays use checked signed
64-bit milliseconds matching the Android uptime clock. Host CheckJNI
tests synthetic queue identity, a long delay, overflow rejection, and
the fact that removing from an unrelated Handler does not erase work
submitted by the original. No actual timing benchmark is claimed.


The in-tree Android fixture also generates a separate Handler Runnable DEX,
posts/removes a short app-local delayed request, then posts the same
callback once. The emulator requires exactly one main-thread marker per
Activity, including warm-resume and replacement. The independent
consumer template remains a minimal Runnable-only project.

### App-scoped filesystem capacity

StatFs reads only the filesystem behind an Android-provided app-specific
files/cache directory. External primary directories can be absent.
Available/free/total values are unsigned byte counts after validating
the signed Java result; they are not app quota guarantees. The helper
does not accept arbitrary paths, inspect files, allocate space, or evict
anything. See [StatFs](https://developer.android.com/reference/android/os/StatFs)
and [Android 15 implementation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/os/StatFs.java).
Host fixtures check synthetic values above 32-bit range and a missing
external cache; Android smoke checks the app's own internal capacity.

### Bounded APK asset descriptor

The public [NDK asset API](https://developer.android.com/ndk/reference/group/asset)
returns a fresh descriptor plus a 64-bit start and length for an uncompressed
asset. [AOSP's native implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-mainline-mediaprovider-release/native/android/asset_manager.cpp)
is the reference for this boundary. LutinRS owns the descriptor independently
of the AssetManager and restricts positional and sequential reads to the
validated extent; a caller cannot obtain the surrounding APK descriptor from
this API. Compressed assets continue to use the existing streaming reader.
This is a bounded data-plane path, not a measured throughput improvement.


### Host capability matrix

The CLI separates the app-owned document READ grant and size APIs (19),
native logical camera membership (29), framework camera pair and stream
templates (30), and correlated audio output profiles (31). Each needs a
live platform check even above its API floor. Camera template matching
does not promise a particular session will open, and optional data may
be absent.

Run `lutinrs capabilities --api 35 --abi arm64-v8a` to plan an Android build
without accessing a device. The stable output distinguishes the native
window's color and rotation APIs, EGL driver-dependent damage/age/timing,
private SurfaceControl transactions, live AVC controls and codec format
diagnostics, and app-owned VoIP event handling. Version eligibility is not
a runtime guarantee. The EGL rows use the toolkit's minimum package API;
a driver probe is still necessary for each extension. Codec, layer and
Telecom permissions and support remain explicit at the point of use.

### Explicit Activity target for an app notification tap

`post_text_notification_with_activity_tap` attaches a same-app
Activity Intent as an immutable, one-shot platform launch token.
It copies the Intent before adding Android's required NEW_TASK launch
flag. The caller gives each independent target a nonzero stable request
code: extras alone do not identify distinct
[PendingIntents](https://developer.android.com/reference/android/app/PendingIntent).
Reusing a code on the same component deliberately replaces the extras
of that token. This uses Android's creator-update semantics and is not
a mechanism for changing anyone else's token. Never put secrets in the
extra data. A denied notification never prepares a token.

The host fixture verifies unique request-code behavior, update semantics
and fixed flags. On API 35, the disposable app's own notification ledger
also checks immutable Activity tokens, separate lookup identities for
different request codes, and the same identity after replacement. Neither
fixture sends a token. This is not proof of cold or warm routing; the
app is responsible for handling later Activity intents.

### App-owned notification replacement alert policy

The [copyable app notification recipe](native-notification-updates.md) shows the normal
submission, same-ID update and cleanup sequence.

`NotificationUpdateAlert::OnlyAlertOnce` opts one submission into
[Android's only-alert-once flag](https://developer.android.com/reference/android/app/Notification.Builder#setOnlyAlertOnce(boolean)).
To update a still-visible notification without asking Android to alert
again, reuse its ID and pass the option with or without the same-app
Activity tap. This does not silence a new notification, alter its channel,
change token identity, trigger an Activity or bypass the permission check.
Old text notifications retain the platform default. The API 35 fixture
checks the Android flag, exact text and single ledger entry across opted
and unopted replacements. No sound, vibration, or OEM behavior was measured.

`TextNotificationPresentation::new` additionally accepts optional expanded
text for [Android BigTextStyle](https://developer.android.com/reference/android/app/Notification.BigTextStyle),
separate from the collapsed body. The existing text and alert-only API
remains plain. The disposable app checks exact multiline/Unicode expanded
text, collapsed text and the absence of expanded content on a later
plain update. The OS still decides actual rendering. No Activity launch,
notification drawer interaction or sound is tested.

### Disposable API 35 notification ledger

The opt-in x86_64 CI APK declares only the notification permission for
this test; normal smoke APKs remain permission-free. The test starts
denied, then temporarily grants only this fixture package. Rust posts to
a dedicated minimum-importance channel, replaces the same ID, and
cancels it. The Android fixture reads only its own
[active notification ledger](https://developer.android.com/reference/android/app/NotificationManager#getActiveNotifications())
to confirm content and cleanup, then revokes the permission. This is not
an assertion about physical-device banners, sounds, or tap routing.

### Distinguish missing local notification channels from disabled posting

`MainThread::app_notification_channel_policy` reads the existing
channel's current importance independently from the app's ordinary
permission and system setting. A missing channel is not an existing
channel at importance None. Unknown importance values are preserved.
It neither creates channels nor posts or requests permission. DND,
group settings and other system conditions may still affect delivery.

The Android fixture creates and deletes only one temporary own channel
in its disposable modern test app without notification permission.
It verifies the native lookup before creation, while present against
the independent framework getter, and after deletion. It never posts.
See [NotificationManager channel lookup](https://developer.android.com/reference/android/app/NotificationManager#getNotificationChannel(java.lang.String))
and [Android notification channel behavior](https://developer.android.com/develop/ui/views/notifications/channels).

The same readback also reports whether the channel has no group,
its group state is unavailable, or Android explicitly reports the
group blocked or not blocked. Group state is read on API 28+ and is
independent from the app permission and the channel importance. The
bridge does not read any group identifiers into Rust, change user
policy or infer that a notification would be delivered. The API 35
fixture compares an ephemeral own group's state to the framework's
readback without posting or granting permission; it does not attempt
to set a protected group restriction. See [channel group blocking](https://developer.android.com/reference/android/app/NotificationChannelGroup#isBlocked()).

The native-audio inventory separates performance preference and platform-chosen
sample rate (AAudio API 26) from optional per-stream spatialization (API 32).
The CLI clears only the platform-version check; results still depend on an
app-owned stream opening and the native readback. See [native audio](native-audio.md).

The NDK C header checks and the shipped Rust JNI table layout now compile
independently on ARM64, ARMv7, x86 and x86-64. The latter uses const assertions
for every typed slot, including throwable inspection and rethrow. Host
CheckJNI and the configured API 35 ART emulator remain separate runtime tests.

### Decode the insets already delivered by an app view

`MainThread::app_window_insets_from_event` (API 30+) checks the Java type
and decodes the borrowed event itself, which may differ from decor-root
insets after a parent handled them. It leaves dispatch and return policy
to the existing view listener; it does not install, replace or remove
one. It reads live IME visibility separately from edge distances and
does not try to obtain stable IME height. The API 35 fixture dispatches
synthetic objects through an app-owned, unattached View and compares all
edges and visibility against the SDK on that callback object. It does
not show an IME or establish keyboard animation behavior.

See [Android's listener contract](https://developer.android.com/reference/android/view/View.OnApplyWindowInsetsListener)
and [WindowInsets](https://developer.android.com/reference/android/view/WindowInsets).

The optional `app_window_insets_animation` snapshot reads the exact
callback object's global raw and interpolated progress and its optional
duration. This does not derive a specific child's displacement. Custom
interpolator overshoot remains intact. The API 35 test constructs SDK
animation objects with known values and a throwing interpolator; the exact
Java throwable returns to the caller. No keyboard UI, animation scheduling
or hardware is involved. See [WindowInsetsAnimation](https://developer.android.com/reference/android/view/WindowInsetsAnimation).

`app_window_gesture_insets_from_event` keeps system gesture areas,
mandatory gesture areas, and tappable-element areas separate. It reads
the current app callback object, does not define or mutate exclusion
rectangles, and does not infer navigation mode. See
[Android's WindowInsets.Type contracts](https://developer.android.com/reference/android/view/WindowInsets.Type).

`app_window_keep_screen_on` and `set_app_window_keep_screen_on` expose
the window's foreground screen-retention flag. The setter masks out
every unrelated bit and checks the window afterward. It is not a
wake lock or panel-power command. Android may allow the screen to
sleep when the app is backgrounded. The emulator checks the exact window
flag and restores it; it does not measure screen-on time or power.
See [Android's app-window screen-retention guidance](https://developer.android.com/develop/background-work/background-tasks/awake/screen-on)
and [Window.setFlags](https://developer.android.com/reference/android/view/Window#setFlags(int,%20int)).

`Env::app_battery_snapshot` reads Android's current protected battery
announcement using a null-receiver sticky query. It installs no
listener, and reports a checked raw level/scale pair: zero is a valid
level and the scale is not presumed to be 100. Plugged state is kept
separate from charge status. No power settings or battery conditions
are changed. See [Android battery monitoring](https://developer.android.com/training/monitoring-device-state/battery-monitoring)
and [BatteryManager](https://developer.android.com/reference/android/os/BatteryManager).

`Env::app_background_policy` (API 28+) pairs the calling app's
`ActivityManager.isBackgroundRestricted` result with its
`UsageStatsManager.getAppStandbyBucket` result. It does not consult
other apps, events, global usage, exemptions, or modify restrictions.
The two observations are independent and do not certify that a job,
alarm, or connection can proceed. See the SDK's
[background restriction](https://developer.android.com/reference/android/app/ActivityManager#isBackgroundRestricted())
and [calling-app standby bucket](https://developer.android.com/reference/android/app/usage/UsageStatsManager#getAppStandbyBucket())
contracts.

### Bounded explicit clipboard paste

`MainThread::paste_plain_text_bounded` reuses the existing foreground paste
path and rejects text whose Java UTF-16 length exceeds the supplied budget
before copying any units into Rust. No truncation or `coerceToText`: the
[existing item text](https://developer.android.com/reference/android/content/ClipData.Item#getText())
is the only source. A URI-only or missing clip returns None; an existing
empty string is still present. An existing String is copied directly; for
other CharSequence types, [length](https://docs.oracle.com/en/java/javase/17/docs/api/java.base/java/lang/CharSequence.html#length())
is checked before conversion and the resulting String is checked again
before copying. This does not bound Android transport. CheckJNI confirms
an oversized CharSequence is not converted, and a misreported short length
does not bypass the final budget. The disposable API 35 fixture covers
plain and styled text with a surrogate pair, the exact limit and one
unit less, empty text and an own URI-only clip with no provider opens.

For an explicit copy action, `copy_plain_text_with_sensitive_hint` marks
the new clip before publishing it using Android's
[sensitive-preview hint](https://developer.android.com/privacy-and-security/risks/secure-clipboard-handling).
An ordinary copy does not set it. This is a UI hint only, not clipboard
access control or proof of redacted rendering. Use a neutral label.
