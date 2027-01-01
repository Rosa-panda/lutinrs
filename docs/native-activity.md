# NativeActivity without a third-party Rust bootstrap

The library implements the Android NDK ANativeActivity entry and lifecycle
callback table directly. An independent example links only the default
LutinRS crate and Android system libraries; it does not use
`android-activity`, `jni-rs`, Java/Kotlin, Gradle callbacks, or our
previous example's bootstrap. The Rust app provides a NativeActivityHandler
state type and exports the normal ANativeActivity_onCreate using the
`rust_native_activity!` macro.

## Owned lifecycle

- Exact NDK structs and sixteen callbacks; Android owns the callback table
  pointer, Rust installs only functions. The original framework instance
  is unclaimed before installation. App state is kept in the NativeActivity
  instance slot by one Rc owner; a callback takes a temporary strong
  reference before accessing state. Destruction clears the instance slot
  before notifying/dropping app state. Reentrant dispatch cannot create
  a second mutable app borrow; caught application panic poisons further
  dispatch, and Rust never unwinds through the C callback.
- Native callbacks run on Android's main thread. A context lends only the
  current JNIEnv, VM handle and app Activity pointer while alive, without
  making an unsafe local reference process-global. Existing direct JNI
  APIs remain usable inside that callback. App-specific worker resources
  must be stopped or handed back before their window/input lifecycle ends.
- Native windows, redraw, resize, focus, content rectangles, configuration
  changes, input queue creation/destruction, low memory and normal
  start/resume/pause/stop/destroy are exposed without a UI design layer.
  The app explicitly retains producer buffers and detaches input queues
  under the documented Android lifetime; our NativeWindow/ALooper modules
  provide that lower-level seam.
- Saved state is a bounded byte snapshot, never native pointers or file
  descriptors. The app returns Rust-owned bytes; the bridge copies into
  a C malloc allocation for Android to free, with outSize set explicitly.
  The initial saved-state view remains valid only during creation.

See [ANativeActivity](https://developer.android.com/ndk/reference/struct/a-native-activity)
and [ANativeActivityCallbacks](https://developer.android.com/ndk/reference/struct/a-native-activity-callbacks),
and the [android-activity native glue](https://github.com/rust-mobile/android-activity)
as a mature comparison. Unlike that separate framework, this path does
not impose a Rust native worker or a UI event pipeline: the application
owns that choice. The direct NDK declarations live in Rust, with
compile-time comparisons of every slot/signature/size on four NDK ABIs.

## Standalone verification

`examples/native-activity` is an independent Cargo project and its lockfile
resolves only itself plus LutinRS. It uses an ordinary Android
NativeActivity manifest, with the compiled Rust cdylib exporting the
native entry. No Java source or alternative native bootstrap. ARM64
compilation, lint, packaging and exported symbol inspection are separate
from actual lifecycle execution. The dedicated free emulator test
launches this APK, checks main-thread create/start/resume/window/input
queue callbacks, verifies a warm resume without another create, and
posts a single synthetic tap only after confirming this disposable emulator
app has focus. Its Rust input handler requests normal finish on the verified
touch-up. The test requires that same Activity's managed queue to detach
before Destroy, with balanced queue lifetimes and no dispatch error. The
density-change fixture then starts a separate process with no finish-on-touch
flag. Both resource callbacks must reach that same second Activity, and the
test restores the prior density override. There is no global input capture
or interaction with another window.

The independent fixture records a distinct instance identity for each create. Android may legitimately recreate the Activity during initial configuration before attaching its window; verification now checks balanced earlier lifetimes and one settled main-thread instance, then requires that exact instance and PID to survive warm pause/resume. A new finish launch must have a distinct process and balanced create/destroy events. This does not treat a restarted or unbalanced Activity as success.

### Direct asset manager

The callback-scoped `NativeActivityContext::assets` borrows the platform's
public `ANativeActivity.assetManager` field. The Rust asset and directory
guards are identical to the JNI-based adapter, but this path performs no JVM
lookup. Children cannot outlive the live Activity callback. The independent
fixture reads its APK's fixed asset before the first JNI query.

`AppAsset::borrow_buffer(max_bytes)` asks the public NDK for a read-only
whole-asset slice. The length limit is checked before Android materializes
the buffer. Rust adds no payload copy; Android may still allocate or inflate
data, as reported by `is_allocated()`. The slice cannot outlive the asset
or overlap a stream mutation. Use streaming or a bounded descriptor for
large assets. The packaged smoke validates identical contents for both
deflated and stored fixtures, including a rejected size limit.

References: [NDK asset buffer](https://developer.android.com/ndk/reference/group/asset#AAsset_getBuffer)
and [AOSP asset backing](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/libs/androidfw/Asset.cpp).

### Native resource configuration snapshots

Both the direct Activity manager and JNI-backed manager can produce a
Rust-owned AConfiguration snapshot. The API supports fallible independent
copies, refreshing an existing allocation, typed layout metrics, and the
complete native diff bit mask (including unknown future flags). Rendering
or resource caches can choose their own invalidation policies without a
Java round trip per configuration comparison. Snapshots are thread-bound,
independent of the borrowed manager, and have deterministic native teardown.
This is the NDK resource configuration, not a window-size measurement or a
substitute for a toolkit's layout engine. Rust-owned resource catalogs can
pass candidates for one logical resource to
`NativeConfiguration::best_resource_match`. It filters using
`AConfiguration_match` before comparing candidates with
`AConfiguration_isBetterThan`. Equal candidates retain order; incompatible
candidates never take part in ranking. The public symbol takes the candidate
being tested first, matching AOSP's implementation even though the argument
description in the NDK header suggests the reverse. An unqualified candidate supplies a
fallback; orientation and night mode can be set explicitly. This does not
resolve package resources or Android overlay priority. The NativeActivity
probe checks an incompatible orientation/night pair, unqualified fallback,
exact match, and stable ties without changing the real device configuration.

To keep a live baseline, create a `configuration_tracker()` from the Activity's
asset manager. From `ActivityEvent::ConfigurationChanged`, call the Activity
context's `refresh_resource_configuration` method. It borrows the Context's
current asset manager through JNI instead of assuming the native pointer
passed at startup still reflects the current resources. It compares
against the last retained native snapshot, then publishes the newest snapshot
to `current()` even when the mask is empty. Two native snapshot allocations
are reused. The manifest must opt in to handling each selected configuration
change, and the app must still redraw or reload resources when appropriate.
The disposable emulator check changes display density and restores the original,
requiring the density bit and the exact old/new DPI on the same Activity main
thread in each direction. It does not treat shell setting output as app evidence.

References: [NativeActivity configuration callback](https://developer.android.com/reference/android/app/NativeActivity#onConfigurationChanged(android.content.res.Configuration)),
[NDK callback contract](https://android.googlesource.com/platform/frameworks/base/+/9e836a7/native/include/android/native_activity.h),
[NDK configuration](https://developer.android.com/ndk/reference/group/configuration)
and [AOSP Android configuration.cpp](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android14-mainline-mediaprovider-release/native/android/configuration.cpp).

### Main Looper input dispatch

`NativeActivityHandler::MANAGE_INPUT` is true by default, so the library
drains this Activity's own queue; implement `input` to consume its events.
Unhandled events return to Android, which keeps the default Back behavior.
Set it to false only if the app attaches its own consumer: Android reports
an ANR about five seconds after the first touch or key that nobody drains.
The dispatch and finish
contracts use the [public NDK input queue](https://developer.android.com/ndk/reference/group/input). The library attaches and
detaches the queue on its lifecycle thread, handles system pre-dispatch,
limits a callback to 32 events and finishes each owned event once. The
Rust handler receives only a borrowed event and returns whether it handled
it. No user callback or input event can outlive the Activity.

Use `ActivityInputQueue::is_managed` to distinguish a successful attachment
from the raw lifecycle path. Apps using a managed queue must not also
attach a manual consumer. An empty nonblocking dequeue retains the
registration; an interrupted dequeue is retried within a fixed bound.
One unexpected read error calls `input_error` and does not unregister
the queue. Repeated read failure or a broken native readiness descriptor
requests normal Activity finish instead of leaving an unresponsive
window or spinning. A panic in a live app lifecycle, saved-state, or
input callback quarantines the Rust handler and immediately requests
normal Activity finish, without awaiting the next input event. An input
handler panic also finishes the current valid event as unhandled. While
a managed input queue remains attached, the bridge can acknowledge later
valid events as unhandled without borrowing the quarantined app. Manual
input mode still leaves queue dispatch to its external owner. No panic
crosses the native ABI. AOSP queues this finish request for normal
[main-thread Android work](https://android.googlesource.com/platform/frameworks/base/+/fd81041/core/jni/android_app_NativeActivity.cpp).
There is no input injection,
event recording, or other-window access.

### Current app window bounds

On an app Activity's main thread, call `app_window_bounds` with
`AppWindowBoundsKind::Current` for the framework window area in the
current mode, or `Maximum` for the maximum allowed area in the current
configuration. It preserves the Android rectangle origin and does not
subtract insets. Query `app_window_insets` separately for system bars,
display cutouts and the keyboard when computing usable space. Neither
bounds snapshot is a physical display-mode size or a measured child View.
The query returns `None` rather than substituting display metrics when
no display is attached. See [Android WindowManager](https://developer.android.com/reference/android/view/WindowManager).
The API 35 fixture compares current and maximum separately to the
foreground Activity's SDK values; it does not exercise split screen or
foldable hardware.

For a stable layout that should reserve both system-bar and cutout space
when bars hide, `app_current_window_layout` returns the current bounds and
those combined insets from the same `WindowMetrics` object. This does not
include the IME; query live keyboard insets separately for a focused editor.
It does not show or hide system bars.

### Native window frame-rate preference

`NativeWindow::request_frame_rate` submits a positive finite content rate
for this app's producer Surface. Android chooses the actual display mode;
a successful hint is not proof of a refresh-rate change. Adaptive and
fixed-source compatibility are explicit, and potentially disruptive
switches require an explicit opt-in. API 30 can submit seamless hints;
API 31 adds change strategies. The library resolves the public symbols
once, clears an existing request with the documented zero rate instead of
requiring a separate clear symbol, and does not silently downgrade a
requested switching strategy.

The independent NativeActivity applies and clears a seamless hint on its
own settled window only. It checks Android's return status, not display
timing. See [Android's native window reference](https://developer.android.com/ndk/reference/group/a-native-window#ANativeWindow_setFrameRateWithChangeStrategy).

### Local and display-space motion coordinates

`MotionEvent::coordinate_spaces(pointer)` reads the current coordinates in
both Android spaces for a single bounded pointer index. Use `local` for
ordinary app hit-testing; `display` is the NDK's raw display-coordinate
value for an event already delivered to the app, not physical panel
pixels or a global pointer sample. Use `historical_coordinate_spaces`
for a single actual historical slot of the same pointer. It reads both
spaces directly rather than reconstructing raw history from a current
offset. The current sample is not eligible as a history fallback.
Out-of-range pointer or history indices are rejected before any getter.

The signatures follow [NDK input](https://developer.android.com/ndk/reference/group/input) and the [Android 15 NDK header](https://android.googlesource.com/platform/frameworks/native/+/refs/tags/android-security-15.0.0_r10/include/android/input.h).
[Android 15 Input.cpp](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/android15-release/libs/input/Input.cpp)
keeps the raw transform separate from local offset. The Android fixture
constructs its own two-pointer event and a historical batch, offsets the
local transform, and checks Java's public local historical coordinates.
After recycling Java's event, Rust reads both native coordinate spaces
for each current and historical pointer and rejects invalid slots.
`MotionEvent::metadata` copies event-wide metadata without walking pointer
samples. It keeps native monotonic down/sample times separate, preserves
Android's raw flag, edge, modifier and button masks, and reports device
ID, source and coordinate precision as carried by the event. These fields
do not identify physical hardware or authenticate input. The
[NDK input contract](https://developer.android.com/ndk/reference/group/input)
and [AOSP getters](https://android.googlesource.com/platform/frameworks/base/+/f51538f444ca9448d194cf184af4fd8f0554d723/native/android/input.cpp)
define the types and time base. The fixture checks explicit values in
Java, then independently checks the Rust snapshot after Java recycles
its original. No event is injected or intercepted.

### Track contacts across reordered events

Use `MotionEvent::contact_change()` to update gesture state. Remember the ID
on `Pressed`, complete the contact on `Released`, and discard it without
committing a click or stroke on `PointerCancelled`. A `GestureCancelled`
invalidates the entire gesture, not a pointer at index zero. Movement does
not carry a contact transition. Hold IDs only within the gesture; Android
can reuse them later, and pointer indices can change between events.
The single-contact cancellation flag is available from API 33. On
earlier versions a per-pointer release does not provide that palm
rejection distinction; do not treat `Released` as evidence that
Android accepted an intentional touch. Whole-gesture cancellation
remains separate. See [Android palm rejection and cancellation flags](https://developer.android.com/develop/ui/views/touch-and-input/stylus-input/advanced-stylus-features).

To read two active contacts into fixed-size arrays from the same event:

```rust
use lutin_android_bridge::native::{InputError, MotionAxis, MotionEvent, MotionSampleTime};

fn sample_pair(event: &MotionEvent<'_>, ids: [i32; 2]) -> Result<([f32; 4], i64), InputError> {
    let mut xy = [0.0; 4];
    let mut time = [0];
    let mut contacts = [None; 2];
    event.axes_for_pointer_ids_into(
        &ids, &[MotionSampleTime::Current], &[MotionAxis::X, MotionAxis::Y],
        &mut xy, &mut time, &mut contacts,
    )?;
    Ok((xy, time[0]))
}
```

Coordinates are local, in the caller's ID order. The timestamp is the
event's monotonic time in nanoseconds. Use `MotionSampleTime::Historical`
only for existing history slots of this event. If any ID is absent,
`PointerOutOfRange` is returned without changing any output buffer. This
does not wait for the missing contact or fall back to another index. The
API 35 fixture copies two synthetic events with opposite pointer ordering
and validates single-contact versus whole-gesture cancellation separately;
neither is evidence of physical palm rejection.

### Explicit committed system Back

Build the app-owned callback through `app_back_listener_spec`, bind it
through the app class loader, then prepare and activate one registration
through `MainThread`. The Activity must allow Android's
[system Back callbacks](https://developer.android.com/reference/android/window/OnBackInvokedCallback)
in its manifest. Use application-level opt-in; per-Activity
overrides are supported from API 34. A nonthrowing registration is
not proof that a disabled dispatcher will deliver Back. Registration
uses default priority and is local to that Activity's dispatcher. It is not a legacy key intercept,
gesture-progress callback, or a change to the standalone starter.

Callback handlers must call `accepts` before touching Rust app state.
It checks the exact fresh receiver and whether its window is still
active. `close` retires local delivery before calling Android with the
same callback object; it may be retried after a Java exception. This
matters because the
[Android dispatcher](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/window/WindowOnBackInvokedDispatcher.java#L364-L445)
can have already posted work. Explicitly close on the main thread and
release the registration when the app no longer handles Back or its
Activity is destroyed. Keeping an old registration alive also keeps
its old Activity reference alive; it does not transfer to a new window. Do not assume that masking a
late callback cancels an already committed system navigation.

### Read one prior exit record for this app

`Env::previous_app_process_exit` asks
[ActivityManager](https://developer.android.com/reference/android/app/ActivityManager#getHistoricalProcessExitReasons(java.lang.String,int,int))
for at most one specified nonzero PID in the app's own package. The
bridge verifies the exact PID and both package and defining UIDs
before reading diagnostic fields, because Android can include an
externally bound service in the returned list. No process name,
description, stack trace, or broad process history is fetched.

An unavailable API and a missing record are separate results. A returned
[ApplicationExitInfo](https://developer.android.com/reference/android/app/ApplicationExitInfo)
contains a wall-clock time and typed reason; only explicit self exit
and signal termination interpret the status field. This is a diagnostic,
not a liveness check: the OS can drop records, and PIDs can be reused.
Call off the main thread. The disposable emulator state-restore test
queries the specific old PID after Android stops that app process.

### Saved-state handoff across process death

The direct NativeActivity fixture uses an opt-in synthetic binary payload
with a source process and Activity identity. The disposable emulator
waits for Android to save the stopped Activity, kills only the cached
fixture process without force-stopping the task, and restores the task
using the same launcher intent. The new process must receive the exact
bytes on Android's main thread and reach a settled Activity. A fresh
cold launch with an empty state, or a recreation within the old process,
cannot satisfy the check.

The native callback gives Android a C-allocator buffer. [AOSP's Java
bridge](https://android.googlesource.com/platform/frameworks/base/+/cfbfafe/core/jni/android_app_NativeActivity.cpp)
copies the bytes into framework state and frees the native allocation.
This is not a claim of application-durable storage or no-copy framework
transport.

### Optional direct serialization into Android's native buffer

Override `NativeActivityHandler::save_native_state` and use
`NativeSavedState::encode` to write a small serialized payload directly
into the allocation Android will take. It is initialized before the Rust
writer runs, sized and bounded up front, and freed on rejection, unwind
or a destroyed Activity before handoff. The old `save_state` Vec callback
still works unchanged through one copy into a C allocation. This avoids
the intermediate Rust Vec when the application opts in, not the
framework's own JNI copy; execution time was not benchmarked.

The ABI is the [NDK NativeActivity callback](https://android.googlesource.com/platform/frameworks/base/+/9e836a7/native/include/android/native_activity.h)
and the same pinned JNI implementation above. The test checks the
direct-encoding marker and the exact binary state in the new app process.

The independent NativeActivity CI fixture also builds an input-unmanaged
variant. Its injected resume panic must retire the matching Activity
without any input being delivered. The normal fixture still runs the
managed input, resume, and save panic regressions separately. These are
disposable runtime tests, not examples of handling input without a queue.

If native bootstrap rejects an invalid restore buffer or a missing callback
table before installing its handlers, it returns the typed error and requests
normal Android retirement while the Activity is still unclaimed. It does not
read the invalid saved bytes, change the callback table on rejection, or
finish an existing instance. This is a request to Android, not synchronous
teardown. See the [NDK NativeActivity lifecycle contract](https://developer.android.com/ndk/reference/group/native-activity).

For state that travels with an Activity, prefer `encode_with_budget` or
`copy_from_with_budget` to put a small app-selected cap on allocation
and serialization. Keep only the fields or durable data keys needed to
reopen a screen. `MAX_BYTES` caps outgoing native state at 48 KiB, below
Android's [saved-state size guidance](https://developer.android.com/guide/components/activities/parcelables-and-bundles).
Larger saves return no buffer before copying or invoking the encoder; do
not rely on state to persist a draft or other durable data. Previously
stored state remains readable at creation up to the separate
`MAX_RESTORE_BYTES` ceiling of 1 MiB. The outgoing cap is not a guarantee:
other state, parcel overhead and concurrent transactions share Binder space.

The invalid-bootstrap CI fixture runs only on the disposable emulator.
It uses an Android-supplied Activity pointer with a synthetic null
restore buffer and positive size, expects typed rejection without entering
the application, then checks that Android retires the Activity.

For positional reads of compressed APK assets, `AppAsset::read_exact_at`
fills an exact caller-owned slice without opening another descriptor or
asking Android for the entire uncompressed buffer. It restores the
original streaming position, including after a short read. If restoration
fails, the error is reported instead of returning successfully. Android
may still seek and decompress internally. Prefer `AssetRegion` for many
random reads of uncompressed large assets. See the
[NDK asset API](https://developer.android.com/ndk/reference/group/asset) and
[Android's compressed asset implementation](https://github.com/LineageOS/android_frameworks_base/blob/652182c4d30d4897138c288f8044432c502567c5/libs/androidfw/Asset.cpp).

Use `AtomicFile::begin_with(.., StageSource::AssetStream { .. }, None)` to stage a bounded range
from a deflated APK asset into app-private storage. It retains the
asset's sequential position and leaves publication to an explicit
commit. No memfd, whole-asset buffer request, or intermediate published
file is needed. Android may still allocate or decompress internally.
For a stored asset with an uncompressed file extent, prefer
`StageSource::AssetRegion` for native file-to-file transfer.
See the [Rust bounded copy contract](https://doc.rust-lang.org/std/io/fn.copy.html)
and [Linux atomic replacement semantics](https://man7.org/linux/man-pages/man2/rename.2.html).

The worker-only `StageSource::AssetStream` stage with a cancellation counter checks a separate
app-owned event counter between bounded native reads and writes. It does
not drain the counter or interrupt a decompression or file syscall
already in progress. A cancellation observed before completion discards
the private stage and restores the asset cursor; only an explicit commit
can publish. See [eventfd readiness semantics](https://man7.org/linux/man-pages/man2/eventfd.2.html).

### Standalone saved-state fixture exit-history check

The disposable pure-native Activity verifies the exact old process's
history outside the UI thread. It derives a checked Application from
the Activity's Context, retains only that Application for a temporary
Rust worker, attaches that worker to Android's VM, and explicitly
releases its global reference before detaching. Startup does not wait
for the operating system's asynchronous exit history to arrive. The
worker retries only while waiting for this exact PID, within a fixed
deadline; a blocked Binder call is not interruptible by that deadline.
The API 35 harness requires a new settled PID, matching restored state on
its main thread and a matching exit-history receipt from a different
thread of the same process. The production library does not start a
worker on its own.

Sources: [application Context](https://developer.android.com/reference/android/content/Context#getApplicationContext()),
[Android JNI thread guidance](https://developer.android.com/ndk/guides/jni-tips),
and [app process exit reasons](https://developer.android.com/reference/android/app/ActivityManager#getHistoricalProcessExitReasons(java.lang.String,int,int)).

The separate ART binding fixture verifies that the public helper
returns the SDK's exact Application identity and distinguishes null,
wrong Context, and a returned non-Application. A throwing Context
keeps the original Java throwable. The fixture checks references only;
it does not open a window or adopt the caller's Activity.

### Android Back references and retirement

A Back guard holds the Activity and dispatcher weakly. The stateless
callback is held strongly until cleanup. Calls promote to a strong
thread-local reference only for their duration. Closing explicitly in
`onDestroy` remains recommended: reference cleanup is not a substitute
for unregistering. A retired Activity cannot activate a prepared guard;
if the dispatcher cannot be promoted for cleanup, close reports
`WindowRetired` and keeps Rust delivery off.

Bind the listener DEX once per application class loader. Retain its
class with `Vm::keep_class`, then use `VmGlobalClass::local` in each new
JNI frame to prepare that Activity's registration. Cache the class, not
the listener instance, Activity, or dispatcher. Each window still owns
and closes its own registration. See
[Android JNI reference lifetime guidance](https://developer.android.com/ndk/guides/jni-tips#local-and-global-references).

On API 35 the disposable fixture checks one binding across two Activity
instances and a dormant registration. It also verifies committed Back,
explicit unregister, Drop with the original Java throwable, and refusal
to activate the dormant guard after its Activity was destroyed.
It does not force collection or measure heap retention on a physical
device.

### Read the Activity window's current state

`MainThread::activity_window_snapshot` reads the supplied app Activity's
window focus, finishing, destruction, multi-window and picture-in-picture
indicators. It never requests focus or switches a window mode. A false
focus value does not prove the Activity is hidden or inactive, and the
five observations are not an atomic lifecycle transition.

API 35 compares these exact bool fields with Android on the main Looper
while the disposable Activity is focused and after it is destroyed.
No real device, multi-window mode change or PiP launch is tested.
See the [Android Activity reference](https://developer.android.com/reference/android/app/Activity).
