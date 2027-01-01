# Rust UI for NativeActivity applications

`lutin_android_bridge::ui` needs feature `ui` (on by default). For a UI-only app
use `default-features = false, features = ["ui"]`.
The application describes the interface in Rust, using the Android framework's
own TextView, Button, EditText, LinearLayout and ScrollView. There is no Java
or Kotlin project, XML layout or third-party UI dependency. Target devices
are listed under Devices in the README (Android 15 and kernel 6.6+);
the generated manifest declares API 35 as its minimum, and `cargo lutinrs apk`
refuses a lower one.
`cargo lutinrs new` generates a complete application to start from.

```rust
use lutin_android_bridge::ui::{App, Id, Node as N, Ui, Update};

const COUNT: Id = Id::new("count");
const ADD: Id = Id::new("add");
#[derive(Default)]
struct Counter(u64);
impl App for Counter {
    fn view(&self) -> N {
        N::column(vec![
            N::text(self.0.to_string()).id(COUNT).size(36.).bold(),
            N::button(ADD, "Add one").height(56),
        ]).padding(20, 12).background(0xfff4f7fb)
    }
    fn clicked(&mut self, id: Id, ui: &Ui<'_>) -> Update {
        if id == ADD {
            self.0 = self.0.saturating_add(1);
            ui.set_text(COUNT, &self.0.to_string());
        }
        Update::None
    }
}
lutin_android_bridge::ui_app!(Counter);
```

## Contract

* `ui_app!` exports the sole NativeActivity entry point. In this mode the
  framework owns the window and input queue. Do not also attach a native
  renderer/input loop to that window. Existing `rust_native_activity!` apps
  keep their original behavior.
* Coordinates are dp; text is sp. Use `-1` for match-parent, `-2` for
  wrap-content, and a zero dimension on the weighted axis. A root always
  fills the inset-aware content area. A scroll view has one vertical child.
* Use distinct names on a screen. `Id::new("tab").at(2)` arrives in
  `App::clicked` with `id.name == "tab"` and `id.index == 2`. For a boundless
  set of data rows use `App::row_click`, not an interned name per record.
  Buttons, rows and columns with an ID are clickable. `Ui::read` returns
  current native text; `set_text` updates one widget. `set_primary_clip` is for explicit
  user actions only.
* Older apps implementing `click(i32, ..)` still receive the same numbers.
  For an ID recognized by `Id::from_raw`, `clicked` runs instead and forwards
  to `click` only by default. Other integers go directly to `click`. Override
  both to handle mixed controls separately. Do not persist process-local IDs.
* `Node::edit(QUERY, text, hint).search_action(FIND)` sends a single-line
  keyboard Search or Enter to the same `App::clicked(FIND, ui)` handler as the
  search button. Read `ui.read(QUERY)` there. Call `ui.hide_keyboard()` after
  successful submission; keep the editor available for invalid input.
* `Update::Rebuild` compares the new description with the mounted tree.
  Use `.key(...)` for page identity and to distinguish siblings. Reused views
  can retain focus, drafts and scroll position; replacing a node can lose them.
- A different root `key` is a different page. Its scroll positions (scrolls and
  lists with an ID) and the drafts of editors without `on_edit` are kept for the
  last 16 pages and return with the key. `ui.forget_page(key)` starts afresh.
  Keep durable drafts in the application, not just in an EditText.
* UI callbacks run on Android's main thread. Use `Task` or a `Waker` for
  worker results. Reserve `tick` for time-driven display changes such as
  playback position (`tick_ms` minimum 32 ms, 0 disables it). Timers pause
  with the Activity. Never retain JNI arguments or `Ui` in a worker.
* Use `back` for in-app navigation; default is `Finish`. Opt into `android:enableOnBackInvokedCallback` in a custom manifest if
  available. APKs without that option also handle legacy BACK key events.
  Always expose in-app navigation as well.

The host can build the descriptions and application logic without a device.
The Android backend creates stateless in-memory DEX callbacks and checks
receiver identity on the main thread. `Ui::files_dir()` refers only to the
application's own internal files directory. No permissions are added by UI.

## Background tasks

Store an `Option<task::Task<T, P>>` in the app (`T` is the result, `P` the
latest progress value). For example, after a document was opened, start this
on the UI thread and keep the returned task:

```rust
use lutin_android_bridge::{native::DocumentImport, task::Task, ui::Ui};
use std::{fs::File, io};

fn read_document(ui: &Ui<'_>, file: File) -> io::Result<Task<io::Result<Vec<u8>>, u64>> {
    Task::spawn(ui.waker(), move |ctx| {
        DocumentImport::new(8 << 20).read(file, || ctx.canceled(), |n, _| ctx.progress(n))
    })
}
```

In `App::wake`, read `task.progress()` and `Task::take(&mut self.pending)`.
`None` means no result yet; `Some(Err(TaskLost))` means the worker ended
without a result. Handle the worker's own `io::Result` inside `Some(Ok(...))`.
`cancel()` requests cooperation but still notifies on completion. Keep the task
until the result arrives: a file may already have been saved. Dropping the task
requests cancellation and discards the result. Existing serial workers can
instead publish to their own queues, then call `ui.waker()`'s cloned handle
from the worker. Wakeups coalesce: drain all ready results on each wake.

## Operate an app from the computer

Debuggable packages, which `cargo lutinrs apk` builds without `--release`, listen on the local
socket `@<package>.lutinrs`. It is reachable through adb only, and the app answers
only adb's shell, root and itself. Release packages do not open it.

`cargo lutinrs ui REQUEST..` sends one request and prints the page after it.
`cargo lutinrs mcp [-s SERIAL] [-p PACKAGE]` is the same as an MCP server; register it
with an AI client as a stdio server with the library checkout as working directory.

* Requests run on the UI thread through the same `App` callbacks as touch and
  keyboard, so `clicked`, `click`, `row_click`, `edited`, `back`, `drag` and `pointer` see no
  difference. A disabled control is refused.
* A page is described from `App::view()` and `App::row()`, so it includes what is
  scrolled out of view. Controls appear as `kind name flags "text"`; the name is
  the `Id` name with `:index`, or the plain number. Give icons a `description`.
* A tap by text needs exactly one match, otherwise the reply lists the candidates.
  Without a matching control it looks through the rows of the lists.
* Toasts are shown with the page for four seconds.
* While a permission dialog, a file picker or another app is in front, the app does
  not answer. Use `device-screen`, `device-tap` and `shot` for those. Labels are
  plain text, not XML: pass the actual characters, including emoji.

### Check a generated UI app on an emulator

From the library checkout, with an API 35 x86_64 emulator running (replace the
serial as needed). Use a fresh project directory. This exercises the generator,
its Cargo aliases, the result-aware packager and the actual UI, not the raw
NativeActivity fixture in CI.

```sh
cargo lutinrs new ui-smoke --package-id dev.lutinrs.smoke.starter -o ../ui-smoke
cd ../ui-smoke
cargo check
cargo api 'file picker' -n 1            # ui::Ui::open_document
cargo lutinrs apk --target x86_64-linux-android
serial=emulator-5554
adb -s "$serial" install -r target/debug/ui-apk/ui_smoke-x86_64.apk
ui() { cargo lutinrs ui -s "$serial" -p dev.lutinrs.smoke.starter "$@"; }
ui start                               # Count primes in the background
ui tap start && ui tap cancel && ui wait 10 Canceled
ui tap start && ui wait 60 '664579 primes up to 10000000'
ui device-screen                       # verify the mounted text, not just view()
```

Cancel while the button is present; completion can win the race. On another
run use `ui device-key HOME` during progress, then `ui start` and wait for the
same count. For system results, replace the generated `src/lib.rs` with the
Rust example from `cargo api ui::Ui::open_document`, rebuild, install with `-r`
and start. `ui tap pick`, `ui device-key BACK`, `ui wait 10 Canceled` should let
you reopen the picker. Choose a test file with `ui device-tap` using the label
from `ui device-screen`; `ui screen` should now show its display name.

## Virtual lists

In a column use `Node::list(id, count, row_height_dp).fast_scroll().height(0).weight(1.)`.
The thumb is opt-in. Build requested rows in `App::row` using the zero-based index;
handle `row_click` and `row_long_click` against the current data. Do not build
all rows or wrap the list in a vertical scroll view. After changing the data,
call `ui.list_changed(id, count)` even if the count is unchanged. An explicit
`ui.list_scroll_to(id, index)` can follow in the same callback. Use `list_first`
and `list_at_end` to preserve browsing position or follow new rows. For adaptive
layouts consult `screen_width_dp()` and `is_night_mode_active()` in `configuration_changed` when
the Activity handles the corresponding configuration changes.

## System document and permission results

A bare `android.app.NativeActivity` has no NDK callbacks for picker and
permission results, so package with `cargo lutinrs apk` from the application
directory, not with cargo-apk alone. It adds `dev.lutinrs.ui.ResultActivity`
(emitted by Rust, no Java compiler) and the service and visibility declarations
requested below, signs with the debug key and prints the final path under
`target/debug/ui-apk/`. Use `--target x86_64-linux-android` for the emulator.
It handles one `ui_app!` cdylib with one Activity.

`cargo lutinrs apk --release` builds a package that is not debuggable and signs
it with your own keystore, found as cargo-apk 0.10 finds it: the variables
`CARGO_APK_RELEASE_KEYSTORE` and `CARGO_APK_RELEASE_KEYSTORE_PASSWORD`, or
`path` and `keystore_password` under `[package.metadata.android.signing.release]`.
The variables keep the password out of the repository. Only the final signing
step reads that keystore, and its password reaches apksigner through the
environment, never a command line. cargo-apk, which signs its own intermediate
package on the way, gets the debug keystore in place of the release one, so it
and the build scripts it runs never see the release password; that package is
taken apart and its signature is not in the result. The debug keystore must
exist: a build without `--release` creates it. The release build stops with an
error if the manifest is debuggable, for example with `debuggable = true` under
`[package.metadata.android.application]`. The keystore holds one
key. The path is `target/release/ui-apk/`. Keep the keystore: Android installs
an update only when it is signed with the same key. It must be outside the
`assets` and `resources` folders, or the build stops before packaging. Builds
of one profile (debug or release) for several ABIs run one at a time.

Android's automatic backup applies unless the app says otherwise:
`allow_backup = false` under `[package.metadata.android]` turns it off, in debug
and release builds alike. The packager writes it as `android:allowBackup`, and
stops with an error if the generated manifest already holds a different value.
`cargo lutinrs doctor` lists what the build environment is missing.

* `ui.open_document("image/*")` or `ui.open_document("*/*")` opens a system
  picker. `Err` means not dispatched and says why. One
  outstanding request is allowed per Activity. `App::document` receives
  `DocumentEvent::Opened { file, name }`, `Canceled` or `Failed(DocumentFailure)`.
  The file can be a pipe. Read on a worker with a size limit. Treat the name
  as untrusted display text, never as a path; it is `None` when the provider
  gives none, so show the app's own word then. `match` the `DocumentFailure`
  to tell the user what happened in the app's language. No permanent grant is taken.
* To save a copy, first finish writing a regular file, usually under `ui.files_dir()`.
  Call `ui.create_document_from_file(&path, "text/plain", "note.txt")`.
  `Err` means no callback: check `UiError::InvalidDocumentMime` (no wildcard
  or parameters), `InvalidDocumentName` (a name, not a path), `DocumentSource`
  (I/O error kind), or the Activity and picker errors. The deprecated
  `export_document` reports only whether dispatch succeeded.
  On `Ok(())`, keep the source unchanged until `App::document` reports
  `Exported`, `Canceled` or `Failed`. Below `files_dir()` the bridge opens
  the source without following symlinks. For other paths, a worker snapshots
  the source in private cache before opening the chosen target for writing,
  so choosing the source itself cannot truncate it before it is read.
  `Exported { bytes }` reports successful provider write and close, not an
  atomic or durable remote commit. A provider may leave a partial file on error.
* The system dialog can pause the Activity. Do not discard pending state on
  that pause. Results are scoped to the original instance and delivered only
  in the foreground; they are not replayed after process death. After a
  recreation the new instance gets `App::request_lost` once, before its first
  `App::resume`: tell the user in the app's words that the last action may not
  have finished. The library shows nothing itself. Keep drafts
  independently. Always handle cancellation and failed dispatch.
* For runtime permissions, declare the permission, check `ui.check_self_permission(name)`,
  then `ui.request_permissions(&[name])` (several names share one dialog).
  Handle `App::request_permissions_result`, one entry per name in request
  order, and recheck before use. For example, `ui::MICROPHONE` is `RECORD_AUDIO`;
  granting it alone never starts recording.
* `native::DocumentImport::new(limit)` bounds bytes read from the current
  cursor. The progress total is optional and may change. Use `temporary` for
  a seekable copy in a private directory, `save_new` or `save_staged` for
  non-overwriting publication. Set idle and overall limits with `timeouts`.

## Notifications

* `ui.notify(id, channel, title, text)` (or `ui.notification_manager().notify(..)` from a
  worker) posts a notification that opens the app when tapped. Needs
  `POST_NOTIFICATIONS` declared and granted. `Err` means nothing was posted and
  says why: `NotificationsOff` (permission missing or notifications turned off for the
  app), `ChannelOff` (the user turned that channel off), `InvalidChannel`.
* The same `id` replaces the earlier notification. Each `id` gets its own tap
  token, so tapping one notification never disables another.
* Android removes a notification when it is tapped (auto-cancel). To keep it,
  use `raw::android::TextNotificationPresentation::keep_after_tap()`; its token
  then works for every tap.
* `channel` is both the channel id and the name shown in system settings: each
  distinct name is its own channel the user can turn off. `"messages"` (any
  case) maps to the original `messages` channel. Keep names stable.
* `ui.notification_manager().cancel(id)` removes one.

## Foreground services and VPN

Opt in under `[package.metadata.android]` and build with `cargo lutinrs apk`. Declare
only what the app uses. `foreground_services = ["microphone"]` adds the
foreground service and notification declarations, **not** `RECORD_AUDIO`.
The other supported types are `dataSync`, `mediaPlayback` and `specialUse`. Obtain notification
and type-specific permissions before starting from the visible Activity.

* `ui.start_foreground_service(kind, notification, worker)` runs the worker independently
  of the page. Register a nonblocking `service.on_stop` callback. A user stop
  requests shutdown: finish writing and return promptly to end the notification.
  System teardown or process death need not wait for cleanup.
* To reconnect after Activity recreation, use a process-local static
  `ui::foreground::Session<S, T>`. Call `start` once (`Err(UiError::ServiceRunning)`
  until the last result is consumed), `attach` on recreation,
  and `poll(&shared)` on resume and wake. Consume the result before restarting.
  Do not store UI references. Recovery after process death requires durable data.
* Feature `vpn` and `vpn = true` add a separate VPN service. Request Android consent with
  `ui.prepare_vpn()` and wait for `App::vpn_permission(true)` before `start_vpn`
  (`Err(UiError::VpnNotPrepared)` otherwise). Selection routes by UID; system control
  traffic may have no application owner. `native::tun_relay` requires `net-tools`.
  Its drop counters cover user-space queues, not loss before reading the TUN.
* With `dns` left empty the VPN announces `VpnOptions::TUNNEL_DNS` (10.111.0.2,
  fd67:7601::2), so DNS enters the tunnel. A `tun_relay` worker needs no code
  for it: the default `RelayHost::connect_to` sends those queries to
  `TunnelNetwork::upstream_dns()`, read from the current network each time, so
  DNS keeps working after a move from Wi-Fi to mobile data. A host that
  overrides `connect_to` returns `ui::vpn::tunnel_dns_target(flow.remote)` for
  flows it leaves alone. A worker that reads the TUN without `tun_relay` must
  answer these addresses itself, or set `dns` to servers it can reach.
* Use `tunnel.network.on_stop(...)` for immediate shutdown. If the worker needs
  to flush local output, opt in with `on_stop_with_cleanup(...)` **instead**.
  The callback must promptly signal shutdown, not perform I/O. Release the TUN
  and all duplicates first, then call `network.tun_closed()` on the worker.
  `Some(remaining)` is a best-effort budget of at most five seconds from the
  user's stop request, not a new timeout. `None` means return without waiting.
  A worker that registered no `on_stop` polls `network.stopped()`: after a stop
  the notification shows "stopping" and the VPN session stays until the worker
  releases the TUN and returns.
  Revocation or service destruction ends foreground protection immediately.
  Persist long-running work incrementally; Android may still kill the process.
* Every notification text is the app's. `ForegroundNotification::new(title, text)`
  takes the main two; `.stop_label(..)` and `.channel(..)` set the Stop button
  and the name shown in the app's notification settings (defaults "Stop" and
  "Foreground tasks"). The VPN's texts are `VpnOptions::notification`
  (`VpnNotification`: running, stopping, closing, canceled, Stop button,
  channel name); its title is `VpnOptions::session`. Defaults are English.
* `foreground::state()` and `vpn::state()` end in `Stopped(StopReason)`:
  `Finished`, `Stopped` (the app's own stop), `NotificationStop`, `Revoked`
  (turned off in Settings or replaced by another VPN), `TimedOut`, `Destroyed`,
  `StartFailed`, `TunnelFailed` or `Panicked`. `match` it to show a message in
  the app's language; `Display` is English, for logs.
* `query_all_packages = true` adds `QUERY_ALL_PACKAGES`, so `installed_applications`
  sees every package (Android hides most without it). `helpers = ["name"]` packages a matching Rust
  binary for the APK's ABI; it grants no additional privileges.

## Display a decoded picture

`Bitmap::from_rgba(width, height, pixels)` accepts tightly packed,
premultiplied RGBA8888 with both sides in 1..=4096 and at most 4,194,304
pixels. Check the `Option`. Decode/sample on a worker before creating the
picture. `Node::image(picture).height(0).weight(1.)` uses Android's
aspect-preserving FIT_CENTER in a column. Cloning a `Bitmap` shares the Rust
bytes. Each new picture is copied into a fresh Android bitmap; the renderer
may still be reading the previous one.

For a preview, mount `Node::image(self.frame.clone()).id(PREVIEW)` with a
finite height. When a frame is ready, store it in `self.frame`, call
`ui.set_image(PREVIEW, self.frame.clone())` and return `Update::None`.
The next rebuild uses the picture from `view()` again. Use `ui.list_changed`
instead for images in recycled list rows.


## Drag and shared storage

Use `.id(id).draggable()` on an enabled button, row or column. `App::drag`
receives one completed drag (fractions of the view width and height, positive
right and down). Android touch slop separates it from an ordinary click;
multitouch and cancellation invalidate the current gesture. Refresh the preview
when a new image is ready, not in response to every input event.

All-files access needs `MANAGE_EXTERNAL_STORAGE` declared.
`Ui::request_manage_external_storage()` opens the package-specific system
settings; there is no automatic grant. Check `Ui::external_storage_directory()` in
`App::resume` and again before operations. This returns the primary shared
root only when currently permitted. Android itself keeps other apps' private
directories, `Android/data` and `Android/obb` out of reach, and the user can
revoke the grant at any time.

For file managers built via `cargo lutinrs apk`, `Ui::view_file` sends an
ACTION_VIEW intent with one temporary read-only content URI. The package's
non-exported provider recognizes only issued tokens, never arbitrary paths.
It keeps up to 16 open descriptors; tokens expire after five minutes or on
process exit. Already opened descriptors are not revocable. There may be no
installed viewer. This feature is independent of `Ui::create_document_from_file`,
which writes to a user-selected destination, not the original.

## Read-only file analysis

Run `native::inventory_files(&root, &relative, &cancel, progress)` on a worker
for a user-selected directory. `relative` is relative to the authorized root.
This returns a `FileInventory` without reading file contents. Display
`inventory.report()` immediately: its empty duplicate list means **not yet
checked**, not a clean scan. When the user requests duplicate detection,
move the inventory to a worker and call `inventory.confirm_duplicates(&cancel,
progress)`. It reuses the candidate list, not an open directory or a long-lived
file descriptor. Progress for this second phase is screened candidates / total
same-size candidates, not bytes. Re-run inventory to include new files.
`native::analyze_files` remains the one-call option for both phases.
The result groups sizes by immediate subdirectory (including a separate
entry for files directly in the directory), ranks large files, and counts
extra copies only after a byte-for-byte comparison. Size, samples and stream
fingerprints filter candidates; none alone establishes duplication. Hard
links do not count twice. `duplicate_bytes` is logical size, not guaranteed
physical savings. This is not an atomic snapshot. Check `partial` and
`skipped`, keep progress callbacks cheap, and require fresh validation and
user confirmation before acting on any result. No scan ever deletes a file.

Android `open_regular_beneath`, `open_directory_beneath` and `AnchoredDirectory`
walk below a trusted absolute root without following links. Keep directory
guards alive throughout use and validate each appended name. `rename_noreplace`
refuses collisions instead of falling back to a potentially destructive rename.
