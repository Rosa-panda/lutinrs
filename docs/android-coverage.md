# Android coverage and ownership

LutinRS is the Rust-owned adapter to Android's framework/NDK boundary. We
read official APIs and other libraries to check behavior and compare
approaches; their bridge code is not the design of our direct JNI core.
System-provided JVM/Android and SDK/NDK tooling remain prerequisites.

| Area | Works in this draft | Fill next, in this order |
| --- | --- | --- |
| Direct JNI ABI | Thread-bound environment, GetVersion, ExceptionCheck, FindClass, and scoped local/global class references | Process-lifetime references with VM-owned cleanup; typed calls and object references |
| Native registration | Shared declaration and DEX generation; direct RegisterNatives and explicit class loading with defining-loader checks | Direct API 26+ scoped binding and instance allocation; next add lifetime-safe process reuse and migrate the sample app |
| Threading and Activity | Direct GetJavaVM/GetEnv and owned attach/detach; runnable smoke example | Direct Activity and UI-thread dispatch, then sample migration |
| Framework components | Interface callbacks; manifest subclass DEX output | Manifest receiver packaging and device acceptance; then services/components when an app needs them |
| Framework and NDK calls | Read device SDK level; scoped Activity Intent integer / text extras; app-internal files/cache paths | Add small API-level-checked modules from actual app needs, e.g. Intent extras and scoped file access |
| Tooling | Scaffold a pinned standalone app, validate declarations, emit DEX | Add explicit packaging checks and a device/benchmark command only as they become repeatable |

The default bridge crate has no third-party runtime dependency. The Runnable
example and CLI starter call the direct path for scoped DEX binding and
Activity dispatch. android-activity remains the app bootstrap and has its
own JNI dependencies; the optional bridge runtime remains a comparison
path. Android device execution is not yet recorded.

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
