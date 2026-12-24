# Private application service binding

The Rust state machine tracks one attempt by a fresh ID. The direct JNI
adapter uses an explicit intent restricted to its own package and an
enabled, non-exported service. It retains the exact Context and
ServiceConnection pair and calls Java without holding a Rust state borrow.
Foreign packages, service scanning and background-start exceptions are
not part of the contract.

Accepted submission is not evidence of a connected service. A callback
can arrive before the result is recorded, a normal disconnect may
reconnect, but null binding and binding death require retiring the
connection. The platform contract requires unbind even when bind
returns false. An exception is not proof no dispatcher exists, and the
adapter must deal with its pending exception before explicitly resolving
cleanup. Release is one-shot, and an uncertain release never makes the
attempt reusable. Desktop tests cover these state transitions only.

References: [Android Context bind and unbind contracts](https://developer.android.com/reference/android/content/Context),
[ServiceConnection callback contract](https://developer.android.com/reference/android/content/ServiceConnection)
and [Android 15 ContextImpl](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/ContextImpl.java).

The read-only preflight uses an explicit app Intent and one
`PackageManager.resolveService(Intent, int)` call. It treats null as
unavailable, checks the exact returned package and class, and keeps
disabled and exported distinct from private/ready. It does not call
bindService. See [PackageManager resolveService](https://developer.android.com/reference/android/content/pm/PackageManager#resolveService(android.content.Intent,%20int)).
The isolated instrumentation package declares one inert private Service
alongside the existing protected Telecom fixture. The preflight checks the
private exact class, rejects the exported class, preserves a missing result,
and rejects another package before querying Android. The metadata preflight itself does not start or bind either service. A
separate round trip in the same probe binds only the non-exported inert
service with an empty local Binder, forwards the exact main-thread callback
and confirms explicit unbind and late callback suppression. It never binds
the protected Telecom service, registers an account, or places calls.

The adapter uses ordinary `BIND_AUTO_CREATE` only and never promotes a
service to foreground. A session must be explicitly unbound on the main
thread; Rust Drop alone only releases its retained references. See
[Android 15 ServiceDispatcher callbacks](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/app/LoadedApk.java).

`private_service_connection_spec` and
`Env::bind_private_service_connection_class` provide the stateless callback
class from Rust-generated DEX. Allocate a callback from the returned
class before that local handle is dropped. Four typed JNI function pointers cover
connect, disconnect, binding death and null binding without handwritten
Java callback code. The class has no Java-side request state and must
be routed by its actual receiver identity. This does not remove the
requirement to declare an app's own Service or explicitly unbind.

A second round trip in the isolated fixture builds and loads that
ServiceConnection in Rust, routes a real Android binder delivery to the
Rust JNI handler, and unbinds it. The Java instrumentation only asks the
main thread to start, read the state, and clean up; no handwritten Java
ServiceConnection is used for this second round trip.

The standalone desktop CheckJNI fixture also exercises all three
submission outcomes through Java signature stubs: accepted, false,
and a pending exception after synthetic dispatcher registration. In the
last case it verifies that no unbind is issued while the exception is
pending, then explicitly handles that test exception before unbinding.
This is JNI lifecycle evidence, not an Android scheduler or service test.

The terminal-callback fixture uses a separate non-exported Service whose
`onBind` always returns null. It requires a true submission result, an
actual main-thread `onNullBinding` through a new generated connection,
no Connected state, and explicit unbind. It is not the false-return
case or a simulated service death. A separate Service keeps the expected
result independent of Android caching the ordinary Service's Binder per
[bound-service lifecycle documentation](https://developer.android.com/develop/background-work/services/bound-services).

Once Android accepts the bind and delivers the exact connected callback,
the session can lend its own Binder as a caller-frame local reference
through `with_connected_binder`. A false submission, disconnect, null
binding, binding death, or explicit unbind does not expose that handle.
Unbinding retires this reference; it cannot revoke independent aliases
or make a liveness guarantee. The API does not issue a transaction or
access an external service. The Android fixture checks object identity
against the framework-delivered Binder and verifies absence after release.

To generate the app's callback ahead of launch:

```sh
lutinrs private-service-callback --package-id dev.example.app --output private-service-connection.dex
```

The default class is `dev.example.app.LutinRsPrivateServiceConnection`.
Use the matching DEX descriptor and four typed Rust callbacks when calling
`Env::bind_private_service_connection_class`. The CLI writes only a new
DEX, never edits a manifest or grants a permission. A Cargo `build.rs` can
use `private_service_connection_spec` directly, as the runnable fixture
does; class loading and native registration still occur only at runtime.

On Android API 29+, `with_connected_native_binder` optionally converts
the observed own-service handle via NDK `AIBinder_fromJavaBinder`. One
all-or-nothing symbol table is cached with a single library reference. It
rejects a remote proxy, balances the single strong reference with
`AIBinder_decStrong`, and can project it back to a JNI local handle in
the same frame. Conversion itself does not perform a transaction, look up
services, expose native pointers or cross into another process. The app
fixture verifies an actual local Binder identity after the Java–NDK–Java
round trip and confirms it is no longer available via the session after
unbind. See [public NDK Binder JNI and ownership APIs](https://developer.android.com/ndk/reference/group/ndk-binder)
and [AOSP Android 15 native binder implementation](https://android.googlesource.com/platform/frameworks/native/+/refs/tags/android-15.0.0_r1/libs/binder/ndk/).

Android 15 can return its existing **borrowed global** JNI reference when
projecting an originally Java-owned local Binder, despite the general
NDK description of a local result. Rust checks the actual
[JNI reference kind](https://docs.oracle.com/en/java/javase/25/docs/specs/jni/functions.html#getobjectreftype),
takes ownership only of transferred locals, and duplicates borrowed
globals with NewLocalRef while the NDK strong owner is alive. It never
deletes a platform-owned global. See
[Android 15 JavaBBinder projection](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/jni/android_util_Binder.cpp#L757-L770).
Desktop CheckJNI verifies both ownership paths and that the borrowed
global remains valid after dropping the Rust-owned copy.

For the service implementation side, a build may also emit an
`android.app.Service` subclass with an exact native
`onBind(Intent): IBinder` override:

```sh
lutinrs private-service-component --package-id dev.example.app --library app_core --output private-component
```

The command writes a DEX and a separate non-exported manifest fragment,
not an APK, installed component or permission. Package both explicitly
and provide the exact native onBind implementation in the named library.
The generated class invokes the public superclass constructor. It does
not start itself, select an external service, or allocate a Binder on
the user's behalf.

The isolated Android fixture also packages a non-exported Service class
emitted by the CLI. Android constructs it and invokes the exported Rust
`onBind` exactly once. The service creates its own local NDK Binder in
Rust; the generated client callback receives that Binder and the normal
owned connection is unbound. The fixture does not publish a ServiceManager
entry, transact with another process, or operate on real user data.

A Rust implementation of the generated Service can return its
`AppLocalBinder` from `Env::return_private_service_binder`. The bridge
rechecks the actual service receiver and its explicit non-exported
declaration, then uses the NDK's Java Binder converter; no raw native
handle is exported. This is for the exact app's callback only. The
fixed local Binder protocol validates the native caller's process ID
before parsing requests, so a forwarded alias does not make it a
cross-process protocol. The fixture's service handler uses synthetic
data only.

The scoped Android connection can invoke the library's fixed scalar
protocol on a Rust-owned endpoint. This uses the existing NDK Parcel
transport and compares the actual class pointer from
[`AIBinder_getClass`](https://developer.android.com/ndk/reference/group/ndk-binder#aibinder_getclass)
with the class created by this library. It never associates a class
on a foreign object. [Pinned AOSP Binder implementation](https://android.googlesource.com/platform/frameworks/native/+/cc2ff7f0976ad91ef6135b89e0e9721c427ae295/libs/binder/ndk/ibinder.cpp)
preserves the original NDK Binder when that Binder is re-imported.
The ART fixture expects a native scalar reply, a typed application
rejection, and rejection of the separate Java-owned Binder without
sending it a transaction.

The same checked scope can exchange app-owned sealed memory over the
fixed NDK Parcel descriptor protocol. The Rust endpoint's configured
length bound applies both ways; the receiver validates the descriptor's
immutable and non-executable seals before returning it. The returned
descriptor is independent of the JNI and Binder lifetimes. The fixture
requires an oversized request to fail before parcel allocation and a
successful reply to remain readable after unbinding.
See [public NDK Parcel descriptor ownership](https://developer.android.com/ndk/reference/group/ndk-binder#aparcel_readparcelfiledescriptor)
and the [pinned AOSP Parcel implementation](https://android.googlesource.com/platform/frameworks/native/+/cc2ff7f0976ad91ef6135b89e0e9721c427ae295/libs/binder/ndk/parcel.cpp).

Use `private-service-component --binding-lifecycle` to add the native
`onUnbind(Intent): boolean` and `onRebind(Intent): void` overrides.
The default continues to require only `onBind`. With the opt-in,
export both native callbacks and return true from onUnbind only when
the app wants Android to deliver onRebind if that Service survives.
The [Android bound-service contract](https://developer.android.com/develop/background-work/services/bound-services)
owns that decision; the library does not start or retain a Service.
The disposable bound-only fixture requires Android to deliver onUnbind
on the actual main thread. It declines rebind, which is not tested here.
