# Save to a new user-selected Android document

Call `MainThread::request_create_document` after a user action. Keep the
outstanding request code and only treat its matching successful result as a
`DocumentCreation::Created` token. An ordinary read selection cannot be
passed to `Env::write_created_document`, and there is no constructor that
turns arbitrary URI text into a writable selection. Android remains the
authority for the current URI permission. The save path does not persist write
permissions or create a file independently of the system picker.

Move the token to an app-owned worker. Attach that worker to the JVM and
use a valid app Context there. The bridge asks ContentResolver for
`openFileDescriptor(uri, "wt")`, explicitly requesting write/truncate on
the chosen new document. Providers can implement mode and transport
details differently; a descriptor may be a pipe. No path or seek
capability is inferred.

Rust borrows the Unix descriptor only during the write closure, using the
Java wrapper's `getFd`, not `detachFd`. Keeping that wrapper alive allows
`close` after success and `closeWithError` after failure, including an
unwinding panic. If using `File::from(fd.try_clone_to_owned()?)`, close that
short-lived duplicate inside the closure. Do not retain it or return before
all writes are complete. A successful close does not promise atomic
publication, a specific provider's durability, or rollback on error.

The host CheckJNI fixture uses an unlinked disposable file and a fake
resolver to check fixed mode, read/write separation, no detach, close
after success, failure notification, null result, invalid descriptor and
close exceptions. The separate API 35 ART test uses a non-exported provider
in the fixture APK, a reliable pipe, and fixed synthetic data. Its reader
checks complete bytes on success and only the partial prefix on abort.
Only the aborted save must carry the provider error. It does not open a real
document, show a picker or request permissions.
References: [Android's Storage Access Framework](https://developer.android.com/training/data-storage/shared/documents-files),
[ContentResolver](https://developer.android.com/reference/android/content/ContentResolver#openFileDescriptor(android.net.Uri,java.lang.String)),
and [Android 15 ParcelFileDescriptor](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/os/ParcelFileDescriptor.java).

## Export a bounded range from a private file

`Env::write_created_document_file_range` streams an app-owned regular
file range to the same exact one-shot Create Document token. Validation
of the source extent and byte budget happens before opening the provider.
It uses positioned reads through caller scratch, without moving the
original file cursor or staging the whole file. An empty range carries
no bytes and still closes a newly chosen document normally.

The source must remain stable for a consistent snapshot. A premature end
of file or failed output calls the same reliable provider error-close
path as an ordinary write. A destination can still contain the partial
prefix; the library cannot promise provider rollback, full durability or
atomic publication. Rejecting the source before open still consumes this
Rust token. No path or arbitrary URI is accepted in place of the picker.

The API 35 fixture uses only a non-exported test provider and a tiny
source file: it verifies exact embedded bytes, original source cursor,
a clean empty save, provider untouched after rejected budget or offset,
and the prefix plus the reliable error after a simulated source shrink.
See [positioned reads](https://doc.rust-lang.org/std/os/unix/fs/trait.FileExt.html#tymethod.read_at)
and [reliable descriptor close](https://developer.android.com/reference/android/os/ParcelFileDescriptor#closeWithError(java.lang.String)).

## Stage an import without detaching the provider

On an attached Android worker, call `Env::stage_selected_document` for
a matching Open Document result. Choose `raw::android::DocumentStage` by
transport; the old `stage_selected_document_*` names are deprecated.

```rust
use lutin_android_bridge::raw::android::{DocumentStage, StagedDocument};

let options = DocumentStage::Import { byte_limit, open_cancel: None };
// SAFETY: this worker owns a live app Context, the picker selection and
// exclusive access to the stream. The destination directory is private.
let staged = unsafe {
    env.stage_selected_document(context, &document, &directory, "input.bin", options)?
};
if let Some(StagedDocument::Import(import)) = staged {
    import.commit_if_absent()?;
}
```

`Ok(None)` means no descriptor was returned. `Import` keeps Java's PFD and status channel
alive, drains at most the chosen byte limit into a private unpublished
file, and reads at most one extra byte to distinguish overflow from EOF.
That byte is never written. A reliable descriptor must pass
`ParcelFileDescriptor.checkError` at EOF; a non-regular descriptor
without reliable status is refused. A regular file can still be imported
when it has no extra peer-status channel. It makes no claim that the
provider supplied a checksum, a consistent file generation or indefinite
availability. The existing `open_selected_document_read` API can still
intentionally detach the raw read fd, but is not a reliable import path.

Nothing is published unless the caller later invokes `commit_if_absent`
on the staged result. Closing the provider, exceeding the byte limit,
detecting an I/O or peer failure, or dropping the result cannot replace
an existing destination. The kernel no-replace rename is required; no
check-then-replace fallback is used. On a directory-sync failure after a
rename, the commit error records that the file was already published.
The ART fixture uses a private synthetic provider and a fresh app cache
directory to verify normal publication, remote error after partial bytes,
exact limit rules and no replacement of a preexisting synthetic file.

## Cancel just the provider open

Construct one `DocumentOpenCancellation` using the current JNI frame and
its owning Java VM. Pass `DocumentStage::Import { byte_limit, open_cancel: Some(&signal) }`
to `stage_selected_document`. An app control thread
can call `request_cancel` before or during the resolver open. The exact
Java CancellationSignal is retained for that one open and localized on
each attached caller; no thread ever shares another thread's JNIEnv.
This operation can call the provider over Binder and is not a UI-thread
nonblocking promise. The returned `Requested` is not evidence the
provider honored the request; provider completion can win the race.
A canceled open can raise Android's `OperationCanceledException` through
the existing JNI error boundary.

The signal cannot be reused for another open. Once opening finishes,
cancellation does not target the file descriptor or the following copy.
The API 35 synthetic fixture checks pre-cancellation from another
attached Rust thread, rejection before the private provider opens,
cancellation while the same-app provider waits in a real resolver open,
ordinary completion, and one-shot reuse rejection. It does not test a
third-party provider or access real documents.

References: [Android CancellationSignal](https://developer.android.com/reference/android/os/CancellationSignal),
[ContentResolver's cancellation-aware overload](https://developer.android.com/reference/android/content/ContentResolver#openFileDescriptor(android.net.Uri,java.lang.String,android.os.CancellationSignal)),
and [pinned Android 15 source](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/os/CancellationSignal.java).

## Cancel a reliable pipe read, including the final EOF probe

`DocumentStage::Pipe(DocumentPipeReadControl { byte_limit, readiness_budget, cancellation: &counter })`
selects the pipe transport for a
user-selected, reliable Android FIFO. It is separate from canceling the
resolver open, and refuses regular files, sockets, or sources without
the provider's reliable status channel. Give it a private eventfd
counter and a post-open readiness budget. A worker can signal the
counter without closing another thread's descriptor or changing shared
descriptor flags. If cancellation and input are both ready, cancellation
wins. Each admitted native splice is bounded, but a filesystem write
can still block; this is not a hard deadline for all I/O.

Exactly at the byte limit, a one-byte nonblocking probe goes into a
separate scratch pipe, never the staging file. A clean EOF and provider
status are still required. No unpublished result is returned on cancel,
timeout, overflow or provider error; an existing app file is unchanged.
The API 35 private-provider fixture checks normal EOF at the exact limit
and cancellation after that many bytes are staged, with the provider
holding its writer open until the Rust call returns. No real DocumentsUI
or physical device is needed for this test.

References: [Android reliable pipes](https://developer.android.com/reference/android/os/ParcelFileDescriptor#createReliablePipe()),
[Linux splice](https://man7.org/linux/man-pages/man2/splice.2.html), and
the existing native staged-pipe readiness implementation.

### One cancel control across both phases

For a user-facing reliable-pipe import, use one
`DocumentPipeImportSession` and `DocumentStage::PipeSession { limits, session: &session }`.
Both pipe modes return `StagedDocument::Import` on a successful read.
Call `request_cancel` on a control worker. It latches the native pipe
counter **before** calling the Java open signal. That ordering prevents
a gap where resolver open has just returned but the worker has not yet
started to wait on the pipe. The receipt distinguishes both requests;
it does not claim that a provider obeyed them or annul a completed
stage. One session is only for one selected resolver open and read.
The ART fixture exercises the combined session during provider open
and at the read-side exact-limit stall.

## Persist read access to an explicitly chosen document

Handle the matching, unmodified `OPEN_DOCUMENT` activity result with
`persistable_document_read` only when your app is offering the user
continued access to their selected file. This inspects the result's
READ and PERSISTABLE flags. It refuses PREFIX, cross-user authority and
non-content inputs for this single-document workflow. The normal open
and import APIs do not automatically persist anything.

Explicitly call `Env::take_persistable_document_read` to request READ,
never WRITE. Store the returned URI in the app's own records. When the
process is recreated, `Env::find_persisted_document_read` checks only
that recorded URI against the OS grant list. It does not reopen the
provider or disclose the other document URIs to Rust. Use the resulting
`selection()` with the existing read/import APIs, which still rely on
Android's access checks. A stored URI is not a guarantee: grants can
be revoked or pruned, a user may be locked, and documents can be moved
or deleted.

Use `release_persisted_document_read` explicitly to give back the
persisted READ bit. Android does not revoke transient grants or close
existing descriptors on release. Grants are per app/user, not scoped
to Rust tokens. Do not use the same URI for this flow and as a tree
root: the public API can apply to coexisting exact and prefix grants
for the same URI and does not expose a way to address them separately.

References: [Android SAF persistence guide](https://developer.android.com/training/data-storage/shared/documents-files#persist-permissions),
[Android 15 ContentResolver](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/content/ContentResolver.java#L2757-L2820)
and [Android 15 URI grant service](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/services/core/java/com/android/server/uri/UriGrantsManagerService.java#L309-L439).
The CheckJNI fixture uses a synthetic resolver. In the
[API 35 cross-package test](https://github.com/Rosa-panda/lutinrs/actions/runs/51308990893/job/158502929462),
a disposable provider and client used different Android UIDs. Android
refused access before any grant, delivered the READ grant via an Activity
result, and let a fresh client process reopen and read the fixed bytes.
After that process gave up the persisted grant, another open was denied.
This did not drive DocumentsUI, reboot the device, or access a real file.

### Optional preflight size

`Env::selected_document_size` asks the selected provider for only the
`OpenableColumns.SIZE` column. A null or missing value is unknown; zero
is a known size, and no cursor/row is unavailable. It rejects a negative
or non-integer size and multiple rows rather than silently coercing or
choosing one. Keep streaming byte limits independent: this value is a
snapshot, not proof of current contents or seekability. It never opens
the data stream and should run off the UI thread. The cursor is closed
after a success or error; if both a read and cleanup throw, the original
Java error continues to the caller.

See [OpenableColumns](https://developer.android.com/reference/android/provider/OpenableColumns)
and the [Android document metadata guide](https://developer.android.com/training/data-storage/shared/documents-files#examine-document-metadata).

## Read a declared provider subsection

For a document already selected by the app, use
`read_selected_document_slice` off the Android main thread when the
provider declares a finite `AssetFileDescriptor` window or returns its
whole-file, zero-offset form backed by a regular file. Some providers
return a slice of a backing file, which the usual
[openFileDescriptor contract](https://developer.android.com/reference/android/content/ContentResolver#openFileDescriptor(android.net.Uri,java.lang.String))
does not accept. Positional reads stay within the declared window or
verified whole-file size; the backing descriptor is never exposed and
an extent larger than the caller's budget is refused.
A zero-length extent is valid. The wrapper closes the provider asset on
success, refusal, and unwind without persisting any additional access.

For importing that section into an app-private file, pass
`DocumentStage::Slice { max_bytes, open_cancel: None }` to `stage_selected_document`.
It transfers the range natively without building a Rust copy of the payload.
The provider owns its descriptor until the transfer finishes; a successful
close is required before handing back `StagedDocument::Slice(file)`. You may
append to this `AtomicFile` and explicitly commit it. Until then the previous
file remains visible. Window failures retain their `DocumentSliceError` in
`DocumentImportError::Slice`. For pipes or other cases without a bounded
regular extent, choose a streaming mode instead.

For a provider that may take time to open, use
`read_selected_document_slice_with_open_cancel` or set `open_cancel: Some(&signal)`
in `DocumentStage::Slice` with a fresh
`DocumentOpenCancellation`. The same one-shot signal type can be used by
either an entire-file open or a subsection open, but never by both. An
app-owned control thread can request cancellation before or during the
[ContentResolver asset open](https://developer.android.com/reference/android/content/ContentResolver#openAssetFileDescriptor(android.net.Uri,java.lang.String,android.os.CancellationSignal)).
It does not interrupt the read callback, bounded transfer or commit after
open. A provider cancellation exception stays pending for the caller.
The API 35 fixture uses app-private synthetic data to check both
pre-cancellation and cancellation while the provider is waiting.

### Preview provider metadata without opening content

Use `selected_document_mime_type` when an app only needs the provider's
reported media type before considering an import. It does not query a
cursor, open content, or infer a type from an extension. Null remains
unknown. The reply is bounded and must be a concrete type without
wildcards or parameters. Provider MIME is advisory, not a signature
check, size limit or grant. Call it off the UI thread.
See [Android ContentResolver.getType](https://developer.android.com/reference/android/content/ContentResolver#getType(android.net.Uri)).

For a selected document, `selected_document_metadata` reads the provider's
display name and optional size in one query. Use the name only as display
text, never as a path or a trustworthy extension. No row is different
from a row with unknown fields; a reported zero-byte size is known.
Pass a UTF-16 copy budget appropriate for the UI (the library also caps
the copy at 4096 units). The old `selected_document_size` still requests
only size when the caller does not need the display name.

### Provider whole files with unknown declared length

The platform's whole-file `AssetFileDescriptor` form may report
`UNKNOWN_LENGTH` and start at zero. The selected-document window reader
then accepts only an opened regular file's current stat size, checked
against the same byte budget and positional read limits. It does not use
cursor metadata, guess an extent from the URI, or reinterpret a stream
or an unknown nonzero offset. A short file during the read is still an
error; this is not a guarantee that a provider keeps the bytes or size
unchanged. Use the bounded streaming path for pipes. See
[Android's whole-file descriptor contract](https://developer.android.com/reference/android/content/res/AssetFileDescriptor#UNKNOWN_LENGTH).

### Scatter from a finite provider window

`SelectedDocumentSlice::read_vectored_at` fills up to sixteen nonempty
mutable slices using the same bounded positional native helper as
stored APK assets. Empty slices are skipped. Only remaining window
bytes can be written, the descriptor cursor stays put, and an early
provider EOF before the declared end is an error if bytes were
requested. The method does not expose the provider descriptor or change
the selected URI grant. Reads can still block; use an app worker.

Linux tests a real backing file with distinct surrounding bytes and
checks its cursor; API 35 checks an app-selected synthetic provider
subsection and untouched suffix. No user document was read.
See [Bionic preadv64](https://android.googlesource.com/platform/bionic/+/master/libc/include/sys/uio.h)
and [preadv](https://man7.org/linux/man-pages/man2/preadv.2.html).
