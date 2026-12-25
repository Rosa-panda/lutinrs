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
