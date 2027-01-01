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
- `raw` and `native` must not refer to public-layer types. The existing exception is the Android implementation of `ui`: `src/raw/widgets.rs`,
  `src/raw/widget_*.rs`, `src/raw/ui_services.rs`, `src/raw/vpn_android.rs` are physically in `raw/`
  (`src/ui.rs` pulls some of them in with `#[path]`) but logically belong to `ui`. The plan is to move them to `src/ui/android/` without changing behavior.
- The Android implementation of `network` is in `src/raw/network_web.rs` `src/raw/network_tls.rs`, and that of `tls` in
  `src/raw/tls_engine.rs`; as above, they belong to their respective public modules.
- Between the Android and host implementations of `ui` there is only one seam: the crate-internal `Platform` trait (`src/ui.rs`).
  The Android implementation is `impl Platform for Frame` in `src/raw/widgets.rs`; host tests use a fake implementation.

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

Rename plan (**planned, not done**):

| Current name | Planned name | Android API |
|---|---|---|
| `ui::Ui::export_document` | `ui::Ui::create_document_from_file` | `ACTION_CREATE_DOCUMENT` |
| `ui::Ui::open_shared_file` | `ui::Ui::view_file` | `ACTION_VIEW` |
| `ui::Ui::share_text` | `ui::Ui::send_text` | `ACTION_SEND` |
| `ui::Ui::request_vpn` | `ui::Ui::prepare_vpn` | `VpnService.prepare` |
| `ui::Ui::start_foreground` / `ui::Ui::stop_foreground` | `start_foreground_service` / `stop_foreground_service` | `Context.startForegroundService` |
| `ui::Ui::permission_granted` | `ui::Ui::check_self_permission` | `Context.checkSelfPermission` |
| `ui::Ui::request_permission` | `ui::Ui::request_permissions(&[&str])` | `Activity.requestPermissions` |
| `ui::App::permission` | `ui::App::request_permissions_result` | `onRequestPermissionsResult` |
| `ui::App::init` | `ui::App::create` | `onCreate` |
| `ui::App::click(id: i32, ..)` | `ui::App::clicked(id: ui::Id, ..)` | `OnClickListener.onClick` |
| `ui::Ui::preference` / `ui::Ui::set_preference` | `get_string` / `edit().put_string` on `ui::Ui::shared_preferences()` | `SharedPreferences` |
| `raw::android::AppPreferences` | `raw::android::SharedPreferences` | Same as above |
| `ui::Ui::copy` + `ui::Ui::try_copy` | Merged into `ui::Ui::set_primary_clip` (returns `Result`) | `ClipboardManager.setPrimaryClip` |
| `ui::Ui::paste` | `ui::Ui::primary_clip_text` | `ClipboardManager.getPrimaryClip` |
| `ui::Ui::haptic` | `ui::Ui::perform_haptic_feedback` | `View.performHapticFeedback` |
| `ui::Ui::keep_screen_on` | `ui::Ui::set_keep_screen_on` | `View.setKeepScreenOn` |
| `ui::Ui::keep_behind_visible` | `ui::Ui::set_translucent` | `Activity.setTranslucent` |
| `ui::Ui::dark_mode` | `ui::Ui::is_night_mode_active` | `Configuration.isNightModeActive` |
| `ui::Ui::width_dp` | `ui::Ui::screen_width_dp` | `Configuration.screenWidthDp` |
| `ui::Ui::installed_apps` / `ui::InstalledApp` | `ui::Ui::installed_packages` / `ui::PackageInfo` | `PackageManager.getInstalledPackages` |
| `ui::Ui::app_icon` | `ui::Ui::application_icon` | `PackageManager.getApplicationIcon` |
| `ui::Ui::shared_storage` / `ui::Ui::request_shared_storage` | `external_storage_directory` / `request_manage_external_storage` | `Environment.getExternalStorageDirectory`, `MANAGE_EXTERNAL_STORAGE` |
| `ui::Ui::incoming_text` / `ui::Ui::return_text` | `process_text_intent` / `set_process_text_result` | `ACTION_PROCESS_TEXT` |
| `ui::Notifier` / `ui::Ui::notifier` / `ui::Ui::cancel_notification` | `ui::NotificationManager` / `notification_manager()` / `.cancel(id)` | `NotificationManager` |
| `ui::Picture` | `ui::Bitmap` | `android.graphics.Bitmap` |
| `audio::VoiceInput` | `audio::AudioInputStream` (paired with `audio::AudioOutputStream`) | AAudio input stream |
| `native::NativeImageDecoder` (9 constructors) | `native::ImageDecoder::new(source, options)` | `AImageDecoder` |
| `native::AppMotionSensors` (one `open_*` per sensor) | `native::SensorManager::open(SensorType)` | `ASensorManager` |
| `native::AtomicAppFile` (11 `begin*`) | `native::AtomicFile` + an options struct | `android.util.AtomicFile` |
| `network::current` / `network::watch` | `network::active_network` / `network::register_default_network_callback` | `ConnectivityManager` |

`click` and `export_document` need more than a rename:

- `click`: changing `click`'s parameter type under the same name cannot be bridged with a `#[deprecated]` forwarder
  (same name, different signature), and today any positive integer can be passed as the id. So the migration adds a new,
  differently named typed callback `clicked(id: ui::Id, ui)` whose default implementation calls the old `click(id.raw(), ui)`.
  During the migration the bridge decides per raw id: a value that `ui::Id::from_raw` maps back to a name
  (`raw >= 0x4000_0000`) dispatches only `clicked(id)`, whose default forwards `click(id.raw())`; an old plain positive
  integer (for example the README counter's `1`/`2` or bare row integers), for which `Id::from_raw` returns `None`,
  dispatches only `click(raw)`. The bridge never mints a new `Id` for such a value and passes its `.raw()`, because that
  would change the number an existing `match` sees. While both exist, the old `click(i32)` also gets a default
  implementation (`Update::None`); today it is required, so an app that implements only `clicked` would fail with
  E0046. The old `click(i32)` entry is removed only after the examples, the README and the starter template
  (`tools/lutinrs/starter/app.rs`, whose `STATUS`/`START`/`CANCEL` are the plain integers 1/2/3) have moved to `ui::Id`.
  This is a deliberate exception to naming rule 4 (callback = Android callback without `on`), because `click` is taken during the migration.
- `export_document`: Android's `ACTION_CREATE_DOCUMENT` only returns a URI that the app then writes. This method also copies
  the given private file into the picked document and reports `DocumentEvent::Exported`, so the name says "from_file".
  `export_document` stays as a `#[deprecated]` forwarder for one release. Downstream apps use it as:
  private staging file → system save dialog → `DocumentEvent::Exported`.

Features with several entry points are consolidated too: the document-reading functions `raw::Env::stage_selected_document_import`,
`stage_selected_document_pipe_import`, `stage_selected_document_slice`, `read_selected_document_slice`
and their `_with_*` variants become one entry point + an options struct.

## 3. Error model

Current state (survey):

- Crate-root `Error`: argument errors from DEX generation (`src/lib.rs`).
- `raw::Error`: a flat enum with 49 variants in the JNI layer (`src/raw.rs`).
- About 100 per-capability enums: `network::Error`, `native::ImageDecodeError`, `native::MediaCodecError`,
  `audio::AudioError`, `native::root::RootError`, `native::NativeActivityError` and others, most wrapping
  `Jni(raw::Error)`.
- About 250 public functions return `io::Result` (files, sockets, memfd). Device-unsupported is expressed as
  `io::ErrorKind::Unsupported` + a typed payload: `native::StrictMemfdUnavailable`, extracted with
  `native::StrictMemfdUnavailable::find` (`src/native/sealed_memory.rs`).
- About 20 `ui::Ui` methods return `bool` ("request dispatched"); the failure reason only goes to the log.
- `ui::Ui::try_copy` returns `Result<(), String>`; `task::TaskLost` means the worker thread panicked.
- Problems: `network::Error::Unsupported` actually means "not inside an Android Activity", not device-unsupported;
  `bool` and `String` cannot be matched.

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
   "Run inspect_tls, check_https or post_https on a worker thread, not the Android UI thread".
4. `bool` is only for "dispatched, the result arrives in a callback". During the renames (section 2), `ui::Ui` request methods change to return
   `Result<(), UiError>`, handing the reasons that today only go to the log to the caller.
5. Panics do not cross the JNI boundary: callback entry points use `catch_unwind` (`src/raw/widget_actions.rs` and others); a user callback panic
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
- **Can cross threads**: `ui::Notifier` (outlives the Activity), `task::Waker`. **Cannot cross threads**: `ui::Ui`,
  `raw::Env`, `audio::VoiceInput` (created, read and dropped on the thread that reads the data).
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

## 5. Cargo features (planned)

Current state: `default = ["media-codec", "socket-io", "vulkan"]`, plus `runtime` (jni-rs adapter).
Generated apps use `default-features = false` (`tools/lutinrs/starter/manifest.toml`).
`cargo api` already shows the features an item needs (`tools/api/src/index.rs`).

Planned features (grouped by capability; sizes are current line counts):

| Feature | Modules | Size |
|---|---|---|
| Always on (no feature) | `task` `history`, the JNI core of `raw`, the generation layer, the file/time/Looper basics of `native` | — |
| `ui` (default) | `ui`, `src/raw/widget*.rs`, `src/raw/ui_services.rs`; also the general foreground service (`ui::foreground`) and the installed-app list (`ui::InstalledApp`, `ui::AppOwner`) once they move out of `vpn*.rs` (step 3) | About 14k lines |
| `network` (default) | `network`, `tls`, `src/raw/network_*.rs` | About 2k lines |
| `audio` (default) | `audio` | About 5k lines |
| `media-codec` (exists) | AAC/AVC/MP4, `native::CameraRecording`, YUV | About 6k+ lines |
| `camera` | Metadata and planning in `src/native/camera_*.rs` | About 4.5k lines |
| `graphics` | EGL, SurfaceControl, HardwareBuffer, Choreographer; `vulkan` (exists) sits under it | — |
| `socket-io` (exists, renamed to `net-tools`) | `native::net_probe`, network interfaces, datagram timestamps | About 2k lines |
| `vpn` | `ui::vpn` (`Tunnel`, `VpnOptions`, `VpnState`), the VpnService parts of `src/raw/vpn*.rs`, `native::tun_relay`; depends on `net-tools` | About 6k lines |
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

0. Wait for the open feature branches (PR #159 captions and the streaming playback/WAV/AAC branch) to merge, then sync all
   feature branches onto main before starting; each later step is one PR, leaf modules first.
1. Add only the feature names, without `cfg` (empty aliases), so docs and `cargo api` can show them first.
2. Leaf modules get `cfg` first: `root`, `body-review`, `telecom` (nothing depends on them).
3. `vpn`; rename `socket-io` to `net-tools` (the old name stays as an alias for one release). Before the `cfg`, move out what
   is not VPN: the foreground service (`src/raw/vpn_foreground.rs`, the service intent and notification code in
   `src/raw/vpn_notification.rs`) and the installed-app list (`InstalledApp` and `AppOwner` in `src/raw/vpn.rs`,
   `src/raw/vpn_apps.rs`). Today `ui.rs` re-exports them and `Ui::start_foreground` / `Ui::installed_apps` use them,
   so they stay in `ui`. Acceptance for this step: the starter template with only `ui` enabled still builds and runs a
   plain foreground service and lists installed apps on Android, without turning on `vpn`.
4. `camera`, `graphics` (`vulkan` moves under `graphics`).
5. `audio`, `network`.
6. `ui` last (first move `src/raw/widget*.rs` into `src/ui/android/`, see section 1).
7. Change `min_sdk_version` / `--min-api` in the generated template, examples and CI from 26 to 35, and delete the API < 35 branches.

## 6. Steps for adding a capability

Template: `src/raw/haptic_support.rs` + `examples/runnable/src/haptic_support_fixture.rs`
+ `docs/native-haptic-support.md`.

1. **Code**: Java class → `src/raw/<capability>.rs`, `pub use` it in `src/raw/android.rs`; NDK →
   `src/native/<capability>.rs`, `pub use` it in `src/native/mod.rs`. Name it per section 2, write errors per section 3.
   Write only the API 35+ path; a missing capability returns `DeviceUnsupported`.
2. **Public entry point**: methods the AI uses go on `ui::Ui` (add a method to `Platform`, with a default implementation for the host and
   the Android implementation in `src/raw/widgets.rs`); async results get a `ui::App` callback; background capabilities get module functions, called on
   a worker.
3. **When a Java callback is needed**, write no Java; generate DEX from Rust:
   - Single-method listener: `Jni::listener` in `src/raw/widgets.rs` (example: `dev.lutinrs.ui.Press` implements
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

- [capabilities.md](capabilities.md): what exists, what is tested, what to add first (P0: HTTP client, photo picker,
  emulator receipts for the `ui` layer, physical-device evidence).
- [AGENTS.md](../AGENTS.md), [llms.txt](../llms.txt): entry points and indexes for AI.
- [rust-ui.md](rust-ui.md): usage details for `ui`.
- The generation layer's invariants are unchanged: DEX is generated only from declarations packaged with the app, no class loading happens on callback paths, and Rust panics do not cross
  JNI. Details are in the doc comments of `src/binding.rs` and `src/dex.rs`.
