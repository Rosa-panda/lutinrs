# Top-level design

LutinRS is a general Android library for AI to call. The target devices **ship with Android 15 (API 35) and run kernel 6.6+**.
This document is the skeleton all new code follows: layering, naming, errors, threads, features, and the steps for adding a capability.
Current capabilities and priorities are in [capabilities.md](capabilities.md); they are not repeated here.

Parts marked "planned" are not done yet: the local AI is working on large features, and once those merge the changes follow the order given here.
**Write new code to the "target" now**, so it never needs renaming later.

**Acceptance criterion**: an AI that has never seen LutinRS can find the interface quickly, use it correctly the first time, and reuse it directly in the next app
without rewriting the lower layers. Every rule below serves this; where a rule conflicts with it, this criterion wins.

**Requirements are stated per capability**: shipping Android 15 + kernel 6.6 is the overall target, not the actual requirement of each interface.
For each capability, the doc comment and `docs/capabilities.md` state three things separately: the minimum API level, the minimum kernel version
(only when a kernel feature is used, e.g. `MFD_NOEXEC_SEAL` needs Linux 6.3), and the required permission or manifest key.
When the device falls short, return a "device unsupported" error that names what is missing; there is no fallback path.

## 1. Layers

| Layer | Modules | Contents | Existing examples |
|---|---|---|---|
| Generation layer (also runs on the host) | `spec` `dex` `binding`, crate-root `interface` `manifest_class` | Validate JNI descriptors, generate DEX for callback classes, load and register them | `src/spec.rs` `src/dex.rs` `src/binding.rs` `src/preferences_listener_dex.rs` |
| `raw` | `raw::Env` `raw::Vm` `raw::Error`, `raw::android::*` | The JNI ABI, plus thin wrappers per **one Java class/service**; `unsafe` is concentrated here | `src/raw/notifications.rs` (NotificationManager), `src/raw/clipboard.rs`, `src/raw/documents.rs` (SAF) |
| `native` | `native::*` | NDK C APIs and kernel calls (AImageDecoder, AAudio, ASensor, memfd, socket) | `src/native/image_decode.rs` `src/native/sealed_memory.rs` `src/native/sensors.rs`, subdirectories `src/native/tun_relay/` `src/native/root/` `src/native/net_probe/` |
| AI-facing public layer | `ui` `task` `network` `tls` `audio` `history` `telecom` | Safe APIs: no raw pointers, no `unsafe`; async results go through `ui::App` callbacks or `task::Task` | `src/ui.rs` `src/task.rs` `src/network.rs` `src/tls/mod.rs` `src/audio/mod.rs` |
| Tools | `tools/lutinrs` `tools/api` `tools/validation` | Generate projects, build APKs, operate the UI remotely; `cargo api` looks up items; emulator acceptance | `tools/lutinrs/src/ui_apk.rs` `tools/api/src/index.rs` |

Dependencies only point downward: public layer → `native` → `raw` → generation layer.

- `native` uses `raw` only to get JNI handles (`src/native/activity.rs` uses `raw::Env`/`raw::Vm`,
  `src/native/atomic_file.rs` uses `raw::android::AssetRegion`).
- `raw` and `native` must not refer to public-layer types. A public module's own Android implementation lives in that module's
  directory, not in `raw/`: `ui` in `src/ui/android/` (`widgets.rs` is the entry point; `src/raw/android.rs` still loads it with
  `#[path]`, so its crate path is `raw::android::widgets`), `network` in `src/network/android.rs` `src/network/android_web.rs`
  `src/network/android_tls.rs`, and `tls` in `src/tls/engine.rs`. The platform-neutral parts of `ui` sit beside `src/ui.rs`
  in `src/ui/` (`diff.rs`, `vector.rs`, `services.rs`, `foreground.rs`, `vpn.rs` and others).
- Between the Android and host implementations of `ui` there is only one seam: the crate-internal `Platform` trait (`src/ui.rs`).
  The Android implementation is `impl Platform for Frame` in `src/ui/android/widgets.rs`; host tests use a fake implementation.

Where new code goes: calls into a Java class → `src/raw/<capability>.rs`; calls into the NDK/kernel → `src/native/<capability>.rs`;
entry points the AI uses directly → the public layer (`ui::Ui` methods, `ui::App` callbacks or module functions), which call into the two layers below.

## 2. Naming

Rules (new code follows them; old names are renamed per the plan in the table below):

1. Type name = the Android class's simple name; NDK types drop the `A` prefix: `AudioRecord`, `ImageDecoder` (AImageDecoder),
   `SharedPreferences`, `NotificationManager`.
2. Method name = the Java method in snake_case; getters drop `get`, `set_` and `is_` are kept:
   `getFilesDir` → `files_dir`, `setKeepScreenOn` → `set_keep_screen_on`, `isNightModeActive` → `is_night_mode_active`.
3. Methods that send an Intent use the action name: `ACTION_OPEN_DOCUMENT` → `open_document`. For `ACTION_CREATE_DOCUMENT`, a method that only returns the URI/descriptor would be `create_document`; the one that also copies a file into it is `create_document_from_file`.
4. `ui::App` callback = the Android callback without `on`: `onResume` → `resume`, `onRequestPermissionsResult` → `request_permissions_result`.
5. Constants use the Android name: permission strings are `RECORD_AUDIO`, `POST_NOTIFICATIONS`.
6. Things with no Android counterpart keep a descriptive name (`ui::Node`, `task::Task`, `native::LocalTime`)
   and get `#[doc(alias = "closest Android name")]`, which `cargo api` finds.
7. When renaming, keep the old name for one release: a forwarding function with `#[deprecated(note = "renamed to create_document_from_file")]`,
   and `#[doc(alias = "old name")]` on the new name. The compiler warning tells the AI the new name directly.
   A return type that changes without a new name (for example `bool` to `Result<(), UiError>`) changes in place: the
   compiler error at each call says what to handle, and a deprecated forwarder would need a second name.

Rename plan. "Done" means the new name is in place and the old name is a `#[deprecated]` forwarder or alias for one release;
`cargo api` lists only the new name and finds it by the old one:

| Old name | New name | Android API | Status |
|---|---|---|---|
| `ui::Ui::open_shared_file` | `ui::Ui::view_file` | `ACTION_VIEW` | Done |
| `ui::Ui::share_text` | `ui::Ui::send_text` | `ACTION_SEND` | Done |
| `ui::Ui::request_vpn` | `ui::Ui::prepare_vpn` | `VpnService.prepare` | Done |
| `ui::Ui::start_foreground` / `ui::Ui::stop_foreground` | `start_foreground_service` / `stop_foreground_service` | `Context.startForegroundService` | Done |
| `ui::Ui::permission_granted` | `ui::Ui::check_self_permission` | `Context.checkSelfPermission` | Done |
| `ui::Ui::request_permission` | `ui::Ui::request_permissions(&[&str])` | `Activity.requestPermissions` | Done |
| `ui::App::permission` | `ui::App::request_permissions_result` | `onRequestPermissionsResult` | Done |
| `ui::Ui::open_settings` | `ui::Ui::start_activity` | `Context.startActivity` | Done |
| `ui::App::init` | `ui::App::create` | `onCreate` | Done |
| `ui::Ui::preference` / `ui::Ui::set_preference` | `get_string` / `edit().put_string` on `ui::Ui::shared_preferences()` | `SharedPreferences` | Done |
| `raw::android::AppPreferences` / `AppPreferenceEditor` | `raw::android::SharedPreferences` / `SharedPreferencesEditor` | Same as above | Done |
| `ui::Ui::copy` + `ui::Ui::try_copy` | Merged into `ui::Ui::set_primary_clip` (returns `Result`) | `ClipboardManager.setPrimaryClip` | Done |
| `ui::Ui::paste` | `ui::Ui::primary_clip_text` | `ClipboardManager.getPrimaryClip` | Done |
| `ui::Ui::haptic` | `ui::Ui::perform_haptic_feedback` | `View.performHapticFeedback` | Done |
| `ui::Ui::keep_screen_on` | `ui::Ui::set_keep_screen_on` | `View.setKeepScreenOn` | Done |
| `ui::Ui::keep_behind_visible` | `ui::Ui::set_translucent` | `Activity.setTranslucent` | Done |
| `ui::Ui::dark_mode` | `ui::Ui::is_night_mode_active` | `Configuration.isNightModeActive` | Done |
| `ui::Ui::width_dp` | `ui::Ui::screen_width_dp` | `Configuration.screenWidthDp` | Done |
| `ui::Ui::installed_apps` / `ui::InstalledApp` | `ui::Ui::installed_applications` / `ui::ApplicationInfo` | `PackageManager.getInstalledApplications` | Done |
| `ui::Ui::app_icon` | `ui::Ui::application_icon` | `PackageManager.getApplicationIcon` | Done |
| `ui::Ui::shared_storage` / `ui::Ui::request_shared_storage` | `external_storage_directory` / `request_manage_external_storage` | `Environment.getExternalStorageDirectory`, `MANAGE_EXTERNAL_STORAGE` | Done |
| `ui::Ui::incoming_text` / `ui::Ui::return_text` | `process_text_intent` / `set_process_text_result` | `ACTION_PROCESS_TEXT` | Done |
| `ui::Notifier` / `ui::Ui::notifier` / `ui::Ui::cancel_notification` | `ui::NotificationManager` / `notification_manager()` / `.cancel(id)` | `NotificationManager` | Done |
| `ui::Picture` | `ui::Bitmap` | `android.graphics.Bitmap` | Done |
| `audio::VoiceInput` | `audio::AudioInputStream` (paired with `audio::AudioOutputStream`) | AAudio input stream | Done |
| `native::NativeImageDecoder` (9 constructors) | `native::ImageDecoder::new(source, options)` | `AImageDecoder` | Done |
| `native::NativeImageSource`, `NativeImageSourceHeader` | `native::EncodedImageSource`, `ImageDecoderHeaderInfo` (the opened decoder and its header; `ImageSource` is the input to `ImageDecoder::new`) | `AImageDecoder`, `AImageDecoderHeaderInfo` | Done |
| `native::NativeF16ImageDecoder`, `NativePackedImageDecoder` | `native::F16ImageDecoder`, `PackedImageDecoder` | `AImageDecoder` output formats | Done |
| `native::NativeImageAnimation`, `NativeAnimatedImageFrame`, `NativeAnimatedFrameUpdate` | `native::ImageAnimation`, `AnimatedImageFrame`, `AnimatedFrameUpdate` | `AImageDecoder_advanceFrame`, `AImageDecoderFrameInfo` | Done |
| `native::NativeImageEncoding` | `native::ImageEncoding` | `AndroidBitmapCompressFormat` | Done |
| `native::NativeAudioCodec` | `native::MediaCodec` | `AMediaCodec` | Done |
| `native::NativeAvcSurfaceDecoder`, `NativeAvcSurfaceEncoder` | `native::AvcSurfaceDecoder`, `AvcSurfaceEncoder` | `AMediaCodec` with an output or input Surface | Done |
| `native::AppMotionSensors`, `raw::Env::app_motion_sensors` | `native::SensorManager` (keeps one typed `open_*` per sensor, each with its own sample type), `raw::Env::sensor_manager` | `ASensorManager` | Done |
| `native::AtomicAppFile` (11 `begin*`) | `native::AtomicFile`: `begin` (empty) or `begin_with(dir, name, StageSource, cancellation)` | `android.util.AtomicFile` | Done |
| `network::current` / `network::watch` | `network::active_network` / `network::register_default_network_callback` | `ConnectivityManager` | Done |
| `native::NativeLooper` | `native::Looper` | `ALooper` | Done |
| `raw::android::NativeConfiguration` | `raw::android::Configuration` | `AConfiguration` | Done |
| `native::NativeSyncFence` | `native::SyncFence` | `android.hardware.SyncFence` | Done |
| `native::AppPerformanceHintSession` | `native::PerformanceHintSession` | `APerformanceHintSession` | Done |
| `native::AppSurfaceLayer` | `native::SurfaceControl` | `ASurfaceControl` | Done |
| `native::AppInputQueue` | `native::InputQueue` | `AInputQueue` | Done |
| `raw::android::AppMemoryInfo` | `raw::android::MemoryInfo` | `ActivityManager.MemoryInfo` | Done |
| `raw::android::AppIntent` | `raw::android::Intent` | `android.content.Intent` | Done |
| `raw::android::AppMainHandler` | `raw::android::Handler` | `android.os.Handler` | Done |
| `raw::android::AppAssets` | `raw::android::AssetManager` | `AAssetManager` | Done |
| `raw::android::AppAsset` | `raw::android::Asset` | `AAsset` | Done |
| `raw::android::AppAssetDir` | `raw::android::AssetDir` | `AAssetDir` | Done |
| `raw::android::AppWindowInsets` | `raw::android::WindowInsets` | `android.view.WindowInsets` | Done |
| `raw::android::AppWindowInsetsAnimation` | `raw::android::WindowInsetsAnimation` | `android.view.WindowInsetsAnimation` | Done |
| `raw::android::AppDisplayMode` | `raw::android::DisplayMode` | `android.view.Display.Mode` | Done |
| `raw::android::AppProcessExit` | `raw::android::ApplicationExitInfo` | `android.app.ApplicationExitInfo` | Done |
| `raw::android::AppStandbyBucket` | `raw::android::StandbyBucket` | `UsageStatsManager.getAppStandbyBucket` | Done |
| `raw::android::AppAudioFocusRequest` | `raw::android::AudioFocusRequest` | `android.media.AudioFocusRequest` | Done |
| `raw::android::AppBackEventSnapshot` | `raw::android::BackEvent` | `android.window.BackEvent` | Done |
| `raw::android::AppSurfaceTextureProducer` | `raw::android::SurfaceTexture` | `android.graphics.SurfaceTexture` | Done |
| `native::NativeActivityContext` | `native::NativeActivity` | `ANativeActivity` | Done |

`click` and `export_document` need more than a rename:

- `clicked` (implemented, compatibility period): Android taps, editor submissions and debug `tap` / `submit` use the same
  dispatch function. If `ui::Id::from_raw` resolves the value, the bridge calls only `ui::App::clicked(id, ui)`.
  Its default forwards to `click(id.raw(), ui)` for existing apps. Otherwise only `click(raw, ui)` runs, with the
  original integer; the bridge never invents a name. `click` now defaults to `Update::None`. List actions, long
  presses and drags retain separate callbacks. The README and default starter use named IDs; a pinned `--rev`
  starter uses the original integer interface so it can target older libraries. Do not remove `click` while
  plain integer controls still depend on it. This is an exception to naming rule 4: `click` was already taken.
- `create_document_from_file` (implemented, compatibility period): Android's `ACTION_CREATE_DOCUMENT` returns a URI.
  This method also copies the supplied file and reports completion in `App::document`. Its `Result<(), UiError>`
  covers dispatch only. `export_document` remains a deprecated boolean forwarder for one release.

Other `App*` / `Native*` types keep their names for now: most have no single Android class (`AppFdSender`,
`NativeTimer`, `AppHintWorkerGroup`), and some are function-pointer types for generated callbacks. New code follows
rule 1 directly. The direct NativeActivity starter templates (`tools/lutinrs/templates/host_direct_*.rs`) still say
`NativeActivityContext`, because `lutinrs new` pins them to a library revision that may predate the rename.

For staging selected documents, use `raw::Env::stage_selected_document` with `raw::android::DocumentStage`
(`Import`, `Pipe`, `PipeSession` or `Slice`). The six old staging methods remain deprecated for one release.
`read_selected_document_slice` and its open-cancellable variant borrow the provider window for a callback
without creating a file; they are separate from staging.

## 3. Error model

Current state (survey):

- Crate-root `Error`: argument errors from DEX generation (`src/lib.rs`).
- `raw::Error`: a flat enum with 49 variants in the JNI layer (`src/raw.rs`).
- Per-capability errors such as `network::Error`, `native::ImageDecodeError`, `native::MediaCodecError`,
  `audio::AudioError`, `native::root::RootError` and `native::NativeActivityError` are `#[non_exhaustive]`;
  match the cases you handle and display the rest. `Display` says what to change. JNI failures wrap `raw::Error`
  (some existing APIs call the variant `Bridge`). `DeviceUnsupported { requires }` names the missing NDK call,
  extension or Vulkan feature, e.g. `AMediaExtractor_getSampleSize (libmediandk.so)`. Runtime failures such as
  a null muxer handle or a camera that reports no value keep their own variants.
- About 250 public functions return `io::Result` (files, sockets, memfd). Device-unsupported is expressed as
  `io::ErrorKind::Unsupported` + a typed payload: `native::StrictMemfdUnavailable`, extracted with
  `native::StrictMemfdUnavailable::find` (`src/native/sealed_memory.rs`).
- `ui::Ui` request methods return `Result<(), UiError>`; `Err` carries the reason and means no callback follows.
  Renamed methods keep their old name as a deprecated `bool` forwarder for one release. Methods whose name did not
  change (`open_document`, `edit_text_in`, `start_vpn`, `request_microphone`, `ui::foreground::Session::start`)
  changed their return type in place; the compiler points at each call.
- `ui::Ui::set_primary_clip` returns `Result<(), UiError>` (it replaced `try_copy`, which returned `Result<(), String>`); `task::TaskLost` means the worker thread panicked.
- `network::Error::NoActivity` means "off Android, or before the Activity initialized the library". Its old name
  `Unsupported` stays as a deprecated variant that is never returned.
- `raw::Error` messages still describe what happened rather than how to fix it; it is the JNI layer that other errors wrap.

Rules (new code follows them):

1. One `<Capability>Error` per capability, `#[non_exhaustive]`, implementing `Display` and `std::error::Error`;
   JNI failures are wrapped as `Jni(raw::Error)`. Functions returning `io::Result` keep `io::Error`, but with a typed payload.
2. A missing device capability gets its own variant, separate from argument errors. No fallback path:

   ```rust
   #[non_exhaustive]
   #[derive(Debug)]
   pub enum PhotoPickerError {
       /// The device lacks this capability. `requires` states what is needed, e.g. "Android 15 (API 35)".
       DeviceUnsupported { requires: &'static str },
       /// Wrong argument; Display says what to change it to.
       InvalidArgument(&'static str),
       /// Name of the manifest permission that is not declared or not granted.
       Permission(&'static str),
       WrongThread,
       Canceled,
       /// Java exception: class name and message.
       Platform(String),
       Jni(crate::raw::Error),
   }
   ```

   Functions returning `io::Result` follow `StrictMemfdUnavailable`: `ErrorKind::Unsupported` + a payload type + `find`.
3. `Display` tells the AI how to fix it, not what happened. Good example: `network::Error::WrongThread`'s
   "Run inspect_tls, check_https, post_https or HttpRequest::send on a worker thread, not the Android UI thread".
4. A request method returns `Result<(), UiError>`: `Ok` means dispatched and the result arrives in a callback (if it has
   one); `Err` means not dispatched, no callback follows, and the variant says what to change. Plain queries may still
   return `bool`.
5. Panics do not cross the JNI boundary: callback entry points use `catch_unwind` (`src/ui/android/actions.rs` and others); a user callback panic
   fails only that one operation (example: a `native::tun_relay::RelayHost` callback panic fails only that flow).

## 4. Lifecycle and threads

- **UI thread**: all `ui::App` callbacks run on the Android main Looper. `ui::Ui<'a>` borrows the current Activity, is not
  `Send`, and cannot be taken out of a callback. Blocking operations (`network::post_https` and others) return `WrongThread` on the main thread.
- **Worker threads**: `task::Task::spawn(ui.waker(), |ctx| ..)` starts a std thread named `lutin-task`.
  `ctx.progress(v)` keeps only the latest value; the closure checks `ctx.canceled()` / `ctx.cancel_flag()` itself.
  Dropping a `Task` = request cancellation and discard the result; `Task::take(&mut slot)` takes the result in `App::wake`;
  a closure panic yields `task::TaskLost`.
- **Waking**: `task::Waker` is Clone and `Send + Sync`, and holds no Activity; multiple `wake` calls in one round are merged,
  at least 16 ms apart. `App::wake` runs only in the foreground; wakes during a pause are delivered on resume.
  On the host, use `task::Waker::disconnected()` to run app logic.
- **Can cross threads**: `ui::NotificationManager` (outlives the Activity), `task::Waker`. **Cannot cross threads**: `ui::Ui`,
  `raw::Env`, `audio::AudioInputStream` (created, read and dropped on the thread that reads the data).
- **JNI attach**: `raw::Vm::with_attached_env` attaches only when needed and detaches only threads it attached itself;
  `raw::Vm::with_current_env` never attaches. Do not cache `raw::Env`; for references kept across calls use
  `raw::VmGlobalInstance`. `raw::android::MainThread` is proof of "currently on the main Looper".
- **Activity recreation**: `cargo lutinrs apk` declares every `configChanges` it can handle in the manifest
  (`tools/lutinrs/src/ui_apk.rs`), so rotation, locale and dark mode do not recreate the Activity; only `App::configuration_changed` is called.
  A real recreation (process killed, or a change not listed) creates a new App with `Default` (`raw::android::UiHost` requires
  `App + Default`), and in-memory state is lost: data that must persist goes to a file or preferences. For in-progress system requests, `save_state`
  keeps only the request code; after an interruption, prompt the user to retry.
- **Work that outlives the Activity**: foreground services use a process-level `static` `ui::foreground::Session`, which is
  `attach`ed again after recreation; late task completion notifications go to the latest UI.
- **Full-window custom drawing**: `native::NativeActivityHandler` + `rust_native_activity!` instead of `ui_app!`;
  callbacks are also on the main thread, and `save_state` stores only bytes.

## 5. Cargo features

Current state (2027-01-01): every capability below is a feature name in `Cargo.toml`, and the default set turns all of
them on, so existing builds keep everything while the move finishes. `socket-io` is kept as an alias of `net-tools` for
one release. `cargo lutinrs new` writes `default-features = false` plus the features a starter app had before the split
(`ui`, `network`, `audio`, `camera`, `graphics`, `telecom`, `body-review`); with `--rev` it writes no list, because an
older commit may not have these names. `cargo api` shows the features an item needs (`tools/api/src/index.rs`).

Which features gate their code today:

| Feature | Gates now | Still always compiled |
|---|---|---|
| `root` | `native::root` | — |
| `body-review` | `native::body_review` | `SO_PEERCRED` check moved to `src/native/peer_credentials.rs`, used by the UI remote check |
| `telecom` | `telecom`, `src/telecom_state.rs`, `src/raw/voip*.rs` and their `raw::android` re-exports | `telecom_binding_class` (build-time DEX for `cargo lutinrs`), `raw::android::DeviceTelecomFeatures`; JNI field helpers moved to `src/raw/jni_fields.rs` |
| `camera` | `src/native/camera_*.rs` except recording | `native::CameraTimestampSource` (moved to `src/native/camera_timestamp.rs`, used by `NativeClockCorrelation`), `raw::android` camera concurrency queries |
| `graphics` | EGL (`egl*.rs`), `egl_image`, `surface_control`, Choreographer with `frame_ticket` and `refresh_slot` | `HardwareBuffer`, `SyncFence`, `surface_commit_state`, `surface_layout` (image decode, YUV and bitmaps use them) |
| `vulkan` | Vulkan files; turns on `graphics` | — |
| `media-codec` | as before; turns on `audio` and `graphics`; `native::CameraRecording` needs `camera` too | — |
| `audio` | `audio`, `src/raw/communication_audio.rs`, `app_audio_focus.rs`, `voice_effects.rs` | `raw::android` audio output inventory |
| `network` | `network`, `tls`, the network part of `Ui` and `src/network/android.rs` | `src/raw/network_*.rs` (socket helpers shared with `net-tools`) |
| `net-tools` | as `socket-io` did | — |
| `vpn` | nothing yet (step 3) | `ui::vpn`, `src/ui/android/vpn*.rs` |
| `ui` | nothing yet (step 6) | `ui`, `src/ui/`, `src/ui/android/` |

Every feature builds alone with `--no-default-features --features <name>` on aarch64 Android and on the Linux host
with clippy `-D warnings`. Items that only a gated module uses carry `#[cfg_attr(not(feature = "..."), allow(dead_code))]`.

Planned features (grouped by capability; sizes are current line counts):

| Feature | Modules | Size |
|---|---|---|
| Always on (no feature) | `task` `history`, the JNI core of `raw`, the generation layer, the file/time/Looper basics of `native` | — |
| `ui` (default) | `ui`, `src/ui/`, `src/ui/android/`; also the general foreground service (`ui::foreground`) and the installed-app list (`ui::InstalledApp`, `ui::AppOwner`) once they move out of the VPN files (step 3) | About 14k lines |
| `network` (default) | `network`, `tls`, `src/raw/network_*.rs` | About 2k lines |
| `audio` (default) | `audio` | About 5k lines |
| `media-codec` (exists) | AAC/AVC/MP4, `native::CameraRecording`, YUV | About 6k+ lines |
| `camera` | Metadata and planning in `src/native/camera_*.rs` | About 4.5k lines |
| `graphics` | EGL, SurfaceControl, HardwareBuffer, Choreographer; `vulkan` (exists) sits under it | — |
| `net-tools` (was `socket-io`) | `native::net_probe`, network interfaces, datagram timestamps | About 2k lines |
| `vpn` | `ui::vpn` (`Tunnel`, `VpnOptions`, `VpnState`), the VpnService parts of `src/ui/vpn.rs` and `src/ui/android/vpn*.rs`; depends on `net-tools`. `native::tun_relay` stays in `net-tools`, because `native::root` uses its checksum helpers and `Direction` | About 6k lines |
| `root` | `native::root`; depends on `net-tools` | About 2.7k lines |
| `telecom` | `telecom`, `src/raw/voip*.rs` | About 3.8k lines |
| `body-review` | `native::body_review` | About 400 lines |

Default set = what an ordinary app uses: `ui` `network` `audio`. Generated projects keep `default-features = false`;
the starter template (`tools/lutinrs/starter/manifest.toml`) lists the features it uses explicitly (at least `ui`, once that feature exists),
so a new feature never silently grows an app.

Dependency direction: features only depend downward: core (no feature) ← `audio` ← `media-codec`; `ui` depends only on core;
`ui` and `media-codec` never depend on each other. Code that needs both (for example the UI-side worker that caches codec state
and JNI so callers never touch JNI) lives behind `#[cfg(all(feature = "ui", feature = "media-codec"))]`.
When `media-codec` is split out, account for AAC read-back and `audio::WavPcm16`, which `media-codec` uses from `audio`.
Subtitles split in two. `parse_srt`, `write_srt`, `SubtitleCue` and `overlay_rgba` are plain Rust with no UI and no
Android requirement, so they stay in core (no feature) for batch tools and apps without a screen. Only
`ui::SubtitleOverlay` needs `ui`. Neither part is gated on `media-codec`: cues also draw over hand-made frames and still images.

Migration order (one PR per step; CI builds `--no-default-features`, each feature on its own, and `--all-features`):

0. Done: feature branches merged before the split.
1. Done: feature names added.
2. Done: `root`, `body-review`, `telecom` gate their code.
3. Done: `socket-io` renamed to `net-tools` (alias kept). Left: `vpn` `cfg`. Before it, move out what is not VPN: the
   foreground service (`src/ui/foreground.rs`, the service intent and notification code in
   `src/ui/android/vpn_notification.rs`) and the installed-app list (`ApplicationInfo` and `AppOwner` in `src/ui/vpn.rs`,
   `src/ui/android/vpn_apps.rs`). Today `ui.rs` re-exports them and `Ui::start_foreground_service` / `Ui::installed_applications` use them,
   so they stay in `ui`. `Ui::prepare_vpn`, `Ui::start_vpn`, `Ui::stop_vpn`, `App::vpn_permission`, `UiError::VpnNotPrepared`
   and the `TunnelService` DEX that `cargo lutinrs apk` writes for `vpn = true` get the `cfg` too. Acceptance for this step:
   the starter template with only `ui` enabled still builds and runs a plain foreground service and lists installed apps
   on Android, without turning on `vpn`.
4. Done: `camera`, `graphics` (`vulkan` turns on `graphics`).
5. Done: `audio`, `network`.
6. Left: `ui` last (its Android files are already in `src/ui/android/`, see section 1). The Activity host
   (`raw::android::UiHost`, `with_ui_env`) lives under `ui` too; `rust_native_activity!` apps must build without it.
7. Left: shrink `default` to `ui`, `network`, `audio` once steps 3 and 6 are done, and say so in the release notes,
   because apps that rely on the default set lose the rest.
8. Change `min_sdk_version` / `--min-api` in the generated template, examples and CI from 26 to 35, and delete the API < 35 branches. Done for the template, examples, validation scripts and library code; the CI workflow change is listed for the local maintainer.

## 6. Steps for adding a capability

Template: `src/raw/haptic_support.rs` + `examples/runnable/src/haptic_support_fixture.rs`
+ `docs/native-haptic-support.md`.

1. **Code**: Java class → `src/raw/<capability>.rs`, `pub use` it in `src/raw/android.rs`; NDK →
   `src/native/<capability>.rs`, `pub use` it in `src/native/mod.rs`. Name it per section 2, write errors per section 3.
   Write only the API 35+ path; a missing capability returns `DeviceUnsupported`.
2. **Public entry point**: methods the AI uses go on `ui::Ui` (add a method to `Platform`, with a default implementation for the host and
   the Android implementation in `src/ui/android/widgets.rs`); async results get a `ui::App` callback; background capabilities get module functions, called on
   a worker.
3. **When a Java callback is needed**, write no Java; generate DEX from Rust:
   - Single-method listener: `Jni::listener` in `src/ui/android/widgets.rs` (example: `dev.lutinrs.ui.Press` implements
     `View$OnClickListener`).
   - Reusable callback class: follow `src/preferences_listener_dex.rs`, write `*_spec` and
     `raw::Env::bind_*_class`, which call `binding::bind_embedded` internally.
   - Components that must be declared in the manifest (Service, Receiver): `manifest_class` / `private_app_service_class`,
     and add the manifest entry and the `[package.metadata.android]` switch in `tools/lutinrs/src/ui_apk.rs`.
4. **Doc comment**: the first sentence states the purpose; state this capability's own requirements (API level, kernel version when needed), permission, Cargo.toml keys; `#[doc(alias = "Android name")]`;
   a `no_run` example of at most 20 lines (`cargo api` shows it). Facts only, no advice.
5. **Host tests**: `#[cfg(test)]` in the same file, covering argument validation and error classification; `ui` uses the fake `Platform`.
   Run `cargo test --workspace --all-features`.
6. **Emulator evidence**: in `examples/runnable/src/<capability>_fixture.rs`, log `LutinRS verified <what was done>`,
   and match it exactly in `tools/validation/check-native-core-emulator.sh` or
   `tools/validation/check-emulator-callback.sh`; anything that needs a Java-side driver goes in
   `tools/validation/art/check-*.sh`, printing `lutinrs_<capability>=verified`.
7. **Index**: add a row to the `AGENTS.md` task table (a test checks that the paths exist exactly); add common ones to `llms.txt`;
   update the status and evidence of the matching row in `docs/capabilities.md`.
8. **Features**: once features land (section 5), new modules go under the feature of the capability they belong to.

## 7. Related docs

- [capabilities.md](capabilities.md): what exists, what is tested, what to add first (P0: HTTP client device evidence, photo picker,
  emulator receipts for the `ui` layer, physical-device evidence).
- [AGENTS.md](../AGENTS.md), [llms.txt](../llms.txt): entry points and indexes for AI.
- [rust-ui.md](rust-ui.md): usage details for `ui`.
- The generation layer's invariants are unchanged: DEX is generated only from declarations packaged with the app, no class loading happens on callback paths, and Rust panics do not cross
  JNI. Details are in the doc comments of `src/binding.rs` and `src/dex.rs`.
