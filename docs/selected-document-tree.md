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
