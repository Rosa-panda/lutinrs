# Select an Android storage tree explicitly

Use `MainThread::request_open_document_tree` after an app user's
directory-selection action. This starts Android's standard
`ACTION_OPEN_DOCUMENT_TREE` using the caller's request code, without
specifying a document MIME, preselecting a URI, a destination package or
taking any permissions. The picker decides what can be selected.

Pass only the actual matching Android Activity result to
`ReceivedActivityResult::document_tree_selection`. It accepts only a
bounded content tree-root URI with one opaque encoded identifier and an
offered read flag, not a child-document URI or arbitrary path. Result
metadata distinguishes cancellation, an unrelated callback, bad URI and
absence of the read grant. Additional flags are informational: no URI is
opened, enumerated or persisted and the Android provider still decides
access at each operation.

[Android storage and document picker guide](https://developer.android.com/training/data-storage/shared/documents-files)
and [DocumentsContract](https://developer.android.com/reference/android/provider/DocumentsContract)
define this capability. API 35 intercepts the exact launch intent and
checks synthetic Activity results including percent-encoded IDs, malformed
and oversized input. It does not display a real picker, enumerate a real
directory or claim an Android grant was acquired.

For a bounded immediate listing, pass that root to
`Env::list_selected_document_tree_children` on an attached worker. The
SDK constructs the children URI from the matching tree and its root ID;
the bridge reads only provider document ID, display name and MIME. A list
is bounded by caller limits (at most 64 rows and 16,384 UTF-16 units).
One extra cursor row establishes `has_more` without reading its values.
The bridge does not recurse, sort, open any child, take a grant or infer a
filesystem location from an opaque document ID. It closes the Cursor even
on malformed rows or budget failure. The bounds are for Rust consumption,
not a promise about how much work the provider does.

The API 35 non-exported test provider reorders columns and verifies exact
names and types, cursor closure and no file open. That fixture uses a
synthetic tree selection, not a real DocumentsUI grant.

### Canceling one provider query

Initialize a fresh `DocumentTreeQueryCancellation` on an attached Rust thread
and pass it to `list_selected_document_tree_children_cancellable`. An app
control thread may request cancellation, even before the call; a request is
not confirmation that cancellation won. The signal is single-use. A Java
exception remains pending in the calling JNI frame. Invalid output bounds
are rejected before the query and do not consume the signal.

The [ContentResolver query overload](https://developer.android.com/reference/android/content/ContentResolver)
passes the signal to a cooperating provider. [Android 15's resolver](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/content/ContentResolver.java)
detaches the remote signal before returning the cursor. This API does not
interrupt cursor traversal or imply a time limit. Both the resolver call and
requesting cancellation belong off the UI thread.

The cross-UID acceptance case uses a separate disposable
[`DocumentsProvider`](https://developer.android.com/reference/android/provider/DocumentsProvider)
with fixed metadata and a five-byte read-only test payload. A fixture Activity (not DocumentsUI) returns a
temporary read-prefix grant through the actual Android activity result.
The client must be denied before selection, can list only the authorized
immediate children, remains denied on a sibling root, and is denied again
after force-stop. Neither APK receives the system provider permission.

### Read one file from the listing

Display the metadata in `entries()`. After the app chooses one row, use
`file(index)`; out-of-range indices and directories return no file token.
The token borrows its original tree and row. There is no raw ID/URI input,
no per-row tree copy, and no cached Android permission.

On an attached worker, call `read_listed_document_tree_file_slice` with
a byte limit. Android's [buildDocumentUriUsingTree](https://developer.android.com/reference/android/provider/DocumentsContract)
builds the child URI; Rust passes that local object directly to the resolver,
without formatting then reparsing the child URI. The existing descriptor
window checks length before exposing the borrowed reader and closes the
provider asset once. Android rechecks the live grant on open; the token
does not persist it, expose an unbounded pipe, or open directories.

For cancellation while waiting on the resolver, pass a fresh
`DocumentOpenCancellation` to `read_listed_document_tree_file_slice_cancellable`.
It uses [ContentResolver's signal-aware read overload](https://developer.android.com/reference/android/content/ContentResolver).
The [Android 15 implementation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/core/java/android/content/ContentResolver.java)
forwards that signal to the typed asset open in read mode. A control thread
can request cancellation; Android or the provider may complete first. The
signal is not reused and does not interrupt positioned reads after open.

### Opt-in real picker acceptance

The API 35 emulator workflow input `test_system_document_picker` runs a
separate, discoverable, read-only fixture. The launcher passes no initial
URI. The UI driver cancels one real picker request and then selects only
the uniquely named fixture folder. It validates the matching Android
callback in Rust, a bounded read through the returned tree, denial on the
sibling and in a fresh process, and the absence of a persisted grant.
It does not require the exact read-only flag mask of the direct fixture:
DocumentsUI may offer write and persistable access together with read
and prefix. The test opens the file only for read and never takes the
persistable offer. An unsupported picker layout fails this optional
check; it does not substitute a synthetic result or select a fallback.
