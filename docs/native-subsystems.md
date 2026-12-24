# Native Android subsystem coverage roadmap

LutinRS aims to own the Rust side of Android's public system ABI. It
does not attempt to replace the kernel, ART, Android framework, HAL,
device firmware, or privileged/private service policy. The library
should expose useful low-level extension points, not require an app to
copy JNI/NDK glue or adopt a particular UI. Platform features remain
subject to normal Android permissions and policy.

| Subsystem | Core Rust ownership / ABI to build | Delivery priority |
|---|---|---|
| JNI and ART | Thread/VM-bound local and global references, owned attachment, exact typed function table, exception discipline, trusted bundled callback DEX, distinct app object and class owners | In use; expand exact typed ABI and callback lifecycle where demanded |
| Native audio and app calling | AAudio stream/native callback lifetime, direct MediaCodec byte-buffer AAC and app-owned MP4 container, preallocated SPSC PCM, async control/disconnect, app-owned focus and communication route ownership, explicit app-call consent; later native input and latency/underrun policy | **Active first** |
| Native event loop | ALooper owner and fd registration, poll / wake, tokenized stale event handling, explicit unregister/teardown; no indefinite autonomous loop | Implemented; API 35 disposable emulator confirmed owned worker, timer/fd polling and wake |
| Native graphics / surfaces | ANativeWindow ownership and checked producer lock/post; AHardwareBuffer allocation/write/sync-fence ownership; EGL/Vulkan interop seam | Native resources plus direct EGL context/surface ownership and one-shot NDK frame timing and API33 preferred deadlines plus app-owned EGLImage GPU import and private RGBA producer/consumer queue and direct Vulkan device/queue/fence ownership and optional dedicated AHB image binding; own child SurfaceControl transactions (API29+) |
| Input | App-owned NDK input queue/event lifetime, typed key/touch queries and historical pointer batches, checked pre-dispatch/finish and dedicated-looper registration | Implemented direct layer; native Activity integration in progress |
| Core Android service calls | Typed public framework contracts and explicit callback/resource ownership; app-only VoIP account/audio attributes, transaction state, Consumer acknowledgement and event categories | Local description and callback core implemented; live app call-control adapter remains |
| App-local IPC | Direct NDK Binder private fixed-schema scalar endpoint, same-process fast path, exact parcel ownership | Implemented; no global service discovery or foreign transactions |
| Storage and memory | App-owned dirs/assets, public NDK AssetManager and 64-bit bounded asset regions, user-selected grant-scoped descriptors, direct ASharedMemory allocation/mmap/protection ownership | Native resource/data plane and bounded read regions; additional explicit IPC integration |
| Resource configuration | Native app-owned AConfiguration snapshots, full native diff mask, typed display resource metrics and double-buffered refresh | Direct native resource invalidation and reusable configuration tracking; disposable emulator exercises live density refresh |
| Network | App-owned connection lifecycle over public socket/event contracts; not network discovery, device identifiers or third-party probing | Later |
| Sensors | Direct NDK app-selected acceleration/gyro queue, owner Looper token, bounded typed batches, explicit foreground enable/disable; no continuous tracking | Core implemented; actual disposable virtual sensor test |
| Native workload adaptation | Direct public thermal event observation, atomic change snapshots, explicit headroom rate limit, current-thread performance hints | Implemented; optional device support, no frequency control |
| Packaging / lifecycle | Direct Rust ANativeActivity entry & lifecycle callback table, no third-party bootstrap in standalone example; existing app-owned DEX callbacks and CLI | Direct native entry implemented, actual lifecycle test added |

The host capability command uses the same typed minimum-API inventory as
consumer Rust code. For example, `lutinrs capabilities --api 26 --abi
armeabi-v7a` produces tab-separated rows suitable for checking proposed
platform targets. `too-old` rejects the platform minimum;
`needs-runtime-probe` means code must check device resources, OS policy or
expected platform availability; `api-eligible` only clears the declared API
floor. The command does not query ADB, drivers, hardware, or device policy.

Recent rows distinguish camera readiness and its optional Looper wake
(API 24), camera HDR profile metadata (API 33), user-selected document
save and cancellation during resolver open (API 19), and the no-replace
document publication step (API 30). The calling rows also distinguish
this app's dialer-role observation (API 29) and its own VoIP admission
(API 34). All need a runtime check: camera visibility, metadata support,
URI grants/provider behavior, filesystem support, or the applicable
Telecom permission and app account. These are individual platform floors, not promises that a
generated app can target below its manifest's minimum API.
See [camera metadata and readiness](native-camera-metadata.md) and
[document save and import](created-document-save.md).

Each subsystem should distinguish:

1. **ABI** — the exact native or JNI signatures, constants and API
   availability come from Android headers/source.
2. **Ownership** — resources are typed, scoped, have explicit shutdown,
   and cannot outlive native callbacks or the VM. Rust APIs may add
   reusable no-allocation data paths, but must state the safety contract
   of the native boundary rather than erase it.
3. **Control plane** — callbacks/events, cancellation or failure recovery,
   not hard-wired app business policy. The app owns user decisions,
   routing choices and lifecycle.
4. **Data plane** — authoritative bytes/samples/frames and explicit
   backpressure, limits and checked arithmetic. Avoid Java round trips
   in steady-state native processing where the public NDK allows it.
5. **Acceptance** — host state models, ABI header comparisons, target
   build and real platform callbacks are separately reported. No claim
   of measured performance without the relevant device workload.

Direct EGL is documented in [native-egl.md](native-egl.md).
Native audio work is documented in [native-audio.md](native-audio.md);
current implemented API groups and evidence are tracked in
[android-coverage.md](android-coverage.md). This is an open extension
map, not a claim that every Android API has already been wrapped.


### App-scoped native timing markers

`native::with_native_trace(c"decode thumbnails", || work())` marks a synchronous
Rust operation directly through `libandroid` (`ATrace_*`). It does not start or
configure recording. Fixed static labels have no allocation; the operation
always executes even when no trace is requested. Nested operations close on the
same OS thread on return or unwind. A future's execution is not implicitly
traced. On API 29+, use a `native::begin_native_async_trace` guard to mark a
task explicitly from submission to completion: it may move across threads
and drops with the identical name and unique process-local cookie. Use a
name owned by the application and not shared with another instrumentation
producer. `native::native_trace_counter` emits signed 64-bit app observations
such as queue depth. Newer symbols resolve lazily; API 26–28 retain their
synchronous path. System categories and private tracing are out of scope.
Trace activation can change externally while the operation runs; a recorded
marker or completed pair is therefore not guaranteed by the API.

The disposable API 35 fixture allows shell profiling only in its generated
manifest. The check filters captured records on the emulator to its synthetic
workers and their own PID. It verifies nested markers, two overlapping
same-name spans with distinct cookies on a separate finishing thread, and an
exact signed counter outside the 32-bit range. This is
a correctness check, not a latency benchmark or a recommendation to enable
profiling in consumer production manifests.

References: [public Android NDK tracing](https://developer.android.com/ndk/reference/group/tracing),
[Perfetto app-only ATrace instrumentation](https://perfetto.dev/docs/getting-started/atrace),
and [AOSP NDK tracing implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-mainline-mediaprovider-release/native/android/trace.cpp).

### Borrowed APK asset directory names

App asset directory iteration can borrow the native filename scratch slot
with `next_name` and rewind explicitly before another scan. There is no
filename allocation for matching a known name. Rust rejects advancing
or rewinding while a previous borrowed filename remains in use. The
existing iterator still produces owned UTF-8 names for callers who want
to retain them. This enumerates regular packaged app assets only.

References: [Android NDK assets](https://developer.android.com/ndk/reference/group/asset)
and [AOSP native filename slot and rewind](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-mainline-mediaprovider-release/native/android/asset_manager.cpp).
The Android smoke checks a borrowed lookup and a real rewind in its APK,
and an Android-target compiler check rejects rewinding across a live borrow.

### Scope a route to one native socket

Use `Env::app_socket_network` with a live app-owned Android `Network` to
obtain an opaque routing token. The Rust binding preserves every bit of the
public JNI `long` as the NDK `net_handle_t`; zero is reserved for clearing
the route. `AppSocketNetwork` binds or clears an app-owned unconnected
descriptor through `android_setsocknetwork`, and returns the OS error
without taking descriptor ownership. The application must serialize this
before connecting or using the socket. A token confers no network permissions
and the route may fail if the network was lost. No process, DNS, or other-app
routing is changed.

The regular observer fixture still has only `ACCESS_NETWORK_STATE`. A
separate disposable socket fixture also declares `INTERNET` to create one
idle UDP socket, set and clear its route, and verify a non-socket fails
without being consumed. It sends no packets and makes no DNS requests.

References: [NDK networking](https://developer.android.com/ndk/reference/group/networking)
and [AOSP libandroid socket binding](https://android.googlesource.com/platform/frameworks/base/+/1c42e7caeb0f/native/android/net.c).

### Replace a timerfd schedule without a separate query

`NativeTimer::replace_at` and `disarm_with_previous` pass the optional
old-state slot to Bionic's existing timerfd ABI. The kernel snapshots the
outgoing relative delay and period as it reprograms the same descriptor.
This avoids a separate observation that can disagree with the swap.
Unread expiration counts are cleared, previously delivered readiness may
be stale, and the snapshot is not a restorable absolute phase. The
disposable fixture verifies the old period, clearing an actually pending
tick, disarming, and a fresh wake on the original ALooper token. This
does not change the separate `PhaseAlignedTimer` delivery policy.

References: [Bionic timerfd header](https://android.googlesource.com/platform/bionic/+/46cce4899/libc/include/sys/timerfd.h)
and [Android common kernel timerfd, android14-6.1-2025-06_r9](https://android.googlesource.com/kernel/common/+/refs/tags/android14-6.1-2025-06_r9/fs/timerfd.c).
