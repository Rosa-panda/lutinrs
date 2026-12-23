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
