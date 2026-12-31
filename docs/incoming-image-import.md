# Receive one shared image in a Rust Android app

This guide describes the incoming-image APIs on [draft PR #2](https://github.com/Rosa-panda/lutinrs/pull/2).
Pin a verified Git revision that has these APIs. This is not a facility shipped
by the generated NativeActivity starter, and the earlier main baseline does
not contain this complete flow.

## 1. Inspect the delivery, not the file

Android delivers the Intent to your App. Its manifest and lifecycle determine
how it arrives; this library does not register a chooser target or dispatch
new Intents. Start with a single `ACTION_SEND` and opt into `image/*` only
if your App can handle it. Follow [Android's receive guide](https://developer.android.com/training/sharing/receive)
for its manifest and user-confirmation guidance.

- `ActivityIntent::incoming_image_share` reads typed metadata on API 34+.
  An advertised MIME is a hint, not proof of image format, permission or a readable file.
- The explicit `incoming_image_clip` fallback accepts metadata only when
  `EXTRA_STREAM` is absent, not if it is present with an invalid or null value.
- If you also accept `ACTION_SEND_MULTIPLE`, use `incoming_image_shares`.
  It returns at most eight URIs, in order, or rejects the entire metadata
  result. It does not import or atomically publish a batch of files.
- On API 26–33 these typed getters return `UnsupportedPlatform`. Those
  releases are below the target devices (README, Devices), so add no
  alternative flow for them; report the error. Do not retry as an untyped parse. See the
  [IntentCompat contract](https://developer.android.com/reference/androidx/core/content/IntentCompat).

A delivered URI and its ClipData carrier are not a grant. A receiver can
inspect valid image metadata with no authority to open the stream. Handle
a platform denial as a failed import; do not retry with broader access.

Retain only the bounded metadata your UI needs. Let the user select the
item before the worker opens it. Do not pass local JNI references or a
JNI environment between threads; give the worker its own environment and
local reference to the live receiving Context. Retain any necessary
Activity/grant for the operation; do not treat this temporary share as a
persisted document grant.

## 2. Stage bytes privately on the worker

Choose the transport deliberately. Both methods use current read access to
the explicitly selected URI, reject the Android main thread, and require
an App-private destination directory and caller-selected file name.

| Transport | Worker operation | Cancellation boundary |
| --- | --- | --- |
| Regular file | `Env::stage_received_image_import_with_open_cancel` | Fresh `DocumentOpenCancellation` for resolver open; the returned descriptor's read and local write are not interrupted by this signal. |
| Reliable FIFO | `Env::stage_received_image_pipe_with_session` | Fresh `DocumentPipeImportSession` plus `DocumentPipeImportLimits`. Uses a byte limit and a readiness budget after open, not an end-to-end deadline. |

Use the byte limit for your use case, not a value supplied by the sender. For
the FIFO, request cancellation from a control thread: the operation may
talk to the provider. `resolver_open_finished()` means the open attempt
returned, not that it succeeded. A cancellation receipt confirms an attempt
was made, not that it won a race against completion or undid a write.
Use a new signal or session for each attempt. For a reliable FIFO, an
[Android peer-reported error](https://developer.android.com/reference/android/os/ParcelFileDescriptor#checkError())
discards the stage even if some bytes arrived.

A received URI that points at this app's own provider is refused with
`SharedImageStageError::OwnAppProvider` before anything is opened: another
app cannot make this app read its own private documents for it. Code that
matches every variant of `SharedImageStageError` needs an arm for it; handle
it as a refused share.

## 3. Keep byte acceptance separate from image acceptance

Treat a successful stage as opaque bytes. It exposes the received byte count
and provider reliability, not a decoder. `read_header_exact` lets the
worker check up to 4096 staged bytes from offset zero without reopening the
provider, moving the cursor, or publishing. Use `read_probe_exact_at` to
inspect a small trailer or a bounded byte window elsewhere in the same stage.
A window crossing the recorded end is refused without changing the output.
These are byte probes, not image validation; use your decoder for format
and size checks. Drop the stage if you no
longer want the item. If you keep it, use `commit_if_absent()` into
a **private quarantine location**; it does not overwrite an existing name.
Inspect a commit error before retrying: a directory sync error can be
reported after the file was published.

On API 30+, `StagedDocumentImport::probe_image_header` checks codec MIME
and dimensions against a pixel limit on the already-completed private
stage. It does not reopen the provider, expose a file descriptor, or
publish the name. A failed probe leaves the stage available to drop;
no pixels are decoded.

On API 30+, `probe_native_image_source_header_from_file` can inspect a
completed private encoded file without decoding pixels. Use an independently
opened, exclusive file description: the NDK may share its seek offset with
duplicates. The API admits the encoded length by file metadata and bounds
returned dimensions separately. These are not guarantees about codec
work, full image validity, or EXIF parity with a different decoder. See
[Android NDK ImageDecoder](https://developer.android.com/ndk/reference/group/image-decoder)
and [Android 15's fd implementation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/native/graphics/jni/imagedecoder.cpp#L143-L171).

Open and validate the quarantined file in the App's own decoder before
showing it or moving it to accepted storage. Enforce decoded size limits as
well as the import byte limit. The bridge does not validate image headers,
pixels or decoded size.

## Reproduce the transport checks

The [two-UID receiver fixture](../examples/runnable/src/document_fixture.rs)
shows the exact Rust calls with live app-owned references and a private
destination. The [API 35 validation script](../tools/validation/art/check-persisted-document.sh)
checks Android-delivered read access, exact regular/FIFO bytes, follow-up
staging failures, and disappearance of the temporary grant after force-stop.
It also stages a second file and creates the final name before commit. The
single [no-replace rename](https://man7.org/linux/man-pages/man2/rename.2.html)
refuses the collision: the competing inode and bytes stay unchanged and
the losing stage is cleaned up. The fixed bytes are intentionally not a
decodable image. It uses Activity
result delivery, not a chooser UI or an `onNewIntent` integration test.
Review the draft PR for exact workflow results; this guide makes no physical
device or arbitrary-provider claim.
