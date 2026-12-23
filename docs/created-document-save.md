# Save to a new user-selected Android document

Call `MainThread::request_create_document` after a user action. Keep the
outstanding request code and only treat its matching successful result as a
`DocumentCreation::Created` token. An ordinary read selection cannot be
passed to `Env::write_created_document`, and there is no constructor that
turns arbitrary URI text into a writable selection. Android remains the
authority for the current URI permission. The bridge does not persist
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

## Stage an import without detaching the provider

`stage_selected_document_import` is an Android-only worker operation for
a matching Open Document result. It keeps Java's PFD and status channel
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
its owning Java VM. Pass it to
`stage_selected_document_import_with_open_cancel`. An app control thread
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
