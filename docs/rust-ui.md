# Rust UI for small NativeActivity applications

`lutin_android_bridge::ui` is available with `default-features = false`.
The application describes the interface in Rust, using the Android framework's
own TextView, Button, EditText, LinearLayout and ScrollView. There is no Java
or Kotlin project, XML layout or third-party UI dependency. Use Android API
26+ and package a `cdylib` as `android.app.NativeActivity`, e.g. with
cargo-apk and the `@android:style/Theme.Material.Light.NoActionBar` theme.

```rust
use lutin_android_bridge::ui::{App, Node as N, Ui, Update};

#[derive(Default)]
struct Counter(u64);
impl App for Counter {
    fn view(&self) -> N {
        N::column(vec![
            N::text(self.0.to_string()).id(1).size(36.).bold(),
            N::button(2, "Add one").height(56),
        ]).padding(20, 12).background(0xfff4f7fb)
    }
    fn click(&mut self, id: i32, ui: &Ui<'_>) -> Update {
        if id == 2 {
            self.0 = self.0.saturating_add(1);
            ui.set_text(1, &self.0.to_string());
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
* Assign distinct IDs from `1..0x01000000`. A button, row or column with an
  ID is clickable. `Ui::read` returns the current native text. `set_text`
  updates one text widget. `copy` is for explicit user actions only.
* Prefer `Update::None` for edits and incremental changes. `Rebuild` swaps
  the view hierarchy, losing focus, selection, and scroll. Read edits first.
  The framework owns IME composition. The application owns durable drafts:
  EditText content isn't automatically parceled into Activity saved state.
* All callbacks are on the Android main thread. Offload blocking work and
  poll a bounded channel from `tick` (return a positive `tick_ms`, minimum
  32 ms). Return 0 when idle. A click, drag, Back or document result can
  start or stop polling; unrelated actions do not extend an existing deadline.
  The task is removed on pause and rearmed on resume. `pause`
  can also be used to snapshot changes into an application-owned worker.
  Never retain JNI arguments or the scoped `Ui` in that worker.
* Use `back` for in-app navigation; default is `Finish`. On Android 13+
  opt into `android:enableOnBackInvokedCallback` in a custom manifest if
  available. APKs without that option also handle legacy BACK key events.
  Always expose in-app navigation as well.

The host can build the descriptions and application logic without a device.
The Android backend creates stateless in-memory DEX callbacks and checks
receiver identity on the main thread. `Ui::files_dir()` refers only to the
application's own internal files directory. No permissions are added by UI.

## System document and permission results

A bare `android.app.NativeActivity` has no NDK callbacks for picker and
permission results. For apps using these features build from the standalone
app directory with Rust, cargo-apk 0.10, `ANDROID_HOME`, `ANDROID_NDK_HOME`,
`JAVA_HOME` and the target SDK platform installed:

```sh
cargo run --manifest-path ../lutinrs/Cargo.toml -p lutinrs -- ui-apk --target aarch64-linux-android
# For the emulator use --target x86_64-linux-android
```

Use the **final signed APK under `target/debug/ui-apk/`**, not the intermediate
cargo-apk package. This debug-only command is for one `ui_app!` cdylib and
one Activity, with no extra native libraries. It reuses the generated
manifest, resources and assets, disables default app backup and emits
`dev.lutinrs.ui.ResultActivity` using Rust's DEX writer. `java` runs the SDK
signer, not an application source compiler. `ui-apk` doesn't add permissions.

* `ui.open_document("image/*")` or `ui.open_document("*/*")` opens a system
  picker on a user click. Check the boolean; false means not dispatched. One
  outstanding request is allowed per Activity. `App::document` receives
  `DocumentEvent::Opened { file, name }`, `Canceled` or `Failed(message)`.
  The file can be a pipe. Read on a worker with a size limit. Treat the name
  as untrusted display text, never as a path. No permanent grant is taken.
* For export, finish the source under `ui.files_dir()` first. Call
  `ui.export_document(&path, "text/plain", "note.txt")` and keep its contents
  unchanged through completion. The bridge opens the source without following
  symlinks and streams it on an attached worker to the system-selected target.
  `Exported { bytes }` reports successful provider write and close, not an
  atomic or durable remote commit. A provider may leave a partial file on error.
* The system dialog can pause the Activity. Do not discard pending state on
  that pause. Results are scoped to the original instance and delivered only
  in the foreground; they are not replayed after process death. Keep drafts
  independently. Always handle cancellation and failed dispatch.
* For microphone input, declare only `android.permission.RECORD_AUDIO` as
  needed. Ask via `ui.request_microphone()` on user action, handle
  `App::microphone_permission`, and recheck `ui.microphone_granted()` before
  recording. Granting access never starts recording. Stop input on pause.

## Display a decoded picture

`Picture::from_rgba(width, height, pixels)` accepts tightly packed,
premultiplied RGBA8888 with both sides in 1..=4096 and at most 4,194,304
pixels. Check the `Option`. Decode/sample on a worker before creating the
picture. `Node::image(picture).height(0).weight(1.)` uses Android's
aspect-preserving FIT_CENTER in a column. Cloning a Picture shares the Rust
bytes; each view rebuild copies visible rows to a new Android bitmap.


## Drag and shared storage

Use `.id(id).draggable()` on an enabled button, row or column. `App::drag`
receives one completed drag (fractions of the view width and height, positive
right and down). Android touch slop separates it from an ordinary click;
multitouch and cancellation invalidate the current gesture. Rebuild only
when a new image is ready, not in response to every input event.

Only applications whose core purpose is file management should declare
`MANAGE_EXTERNAL_STORAGE`. Use the ordinary document picker otherwise. On
Android 11+ `Ui::request_shared_storage()` opens the package-specific system
settings; there is no automatic grant. Check `Ui::shared_storage()` in
`App::resume` and again before operations. This returns the primary shared
root only when currently permitted, never other apps' private directories.
Respect Android/data and Android/obb restrictions and permission revocation.

For file managers built via `ui-apk`, `Ui::open_shared_file` sends an
ACTION_VIEW intent with one temporary read-only content URI. The package's
non-exported provider recognizes only issued tokens, never arbitrary paths.
It keeps up to 16 open descriptors; tokens expire after five minutes or on
process exit. Already opened descriptors are not revocable. There may be no
installed viewer. This feature is independent of `Ui::export_document`,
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
