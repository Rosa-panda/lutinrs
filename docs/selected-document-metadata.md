# Size-preserving metadata for a selected Android document

`Env::selected_document_metadata_fields` reads DISPLAY_NAME and SIZE
from one cursor for a caller's explicit selected URI. A name beyond the
smaller of the caller's UTF-16 budget and 4096 code units is returned as
`OverBudget { utf16_units }` with the independent size intact. Rust
does not allocate/copy that Java string's character region or return
a cut surrogate pair. A missing name is distinct; 0 remains a known
size. The provider may construct its Java string before reporting
length, and it may block.

The prior strict convenience method continues to return StringTooLong
for an oversized name. Both paths reject bad types, in-budget malformed
UTF-16 and extra rows; preserve the primary Java exception on cleanup;
and never open contents or change grants. Android fixtures query a
disposable provider exactly once per case and verify one close, zero
content opens, a >4 GiB advisory size, an exact surrogate boundary,
and separate malformed/multirow refusals.

Sources: [OpenableColumns](https://developer.android.com/reference/android/provider/OpenableColumns),
[Cursor](https://developer.android.com/reference/android/database/Cursor)
and [JNI string functions](https://docs.oracle.com/en/java/javase/24/docs/specs/jni/functions.html#string-operations).

The common JNI string copy uses fixed stack scratch for at most 128 UTF-16
units, avoiding a temporary Rust heap buffer for short nonempty values.
Longer allowed strings keep a checked exact-size temporary buffer. Both
paths still return an owned UTF-8 string and reject malformed in-budget
UTF-16. Host and Android compare the 128/129 boundary using a trailing
surrogate pair; Android also rejects an unpaired surrogate on the long
path. This is an allocation-path change, not a latency benchmark.

## Choose bounded positioned reads or whole-document import

A null provider `SIZE` means unknown, not zero. Even a reported size is
metadata rather than a guarantee of the opened descriptor's extent or
its ability to support positioned reads. Keep an independent caller
byte budget instead of allocating or retrying based on this field.

| Consumer need | API on an attached app worker | Contract |
| --- | --- | --- |
| Inspect or read a byte range of an explicitly selected document | [`read_selected_document_slice`](../src/raw/document_slice.rs) | Uses the opened asset's declared window. If its declared length is unknown and its start is zero, a regular-file stat size may establish a bounded whole-file window. Other unknown extents are refused. This remains a positioned reader, not a stream reader. |
| Import the complete contents of a picker-selected document | [`stage_selected_document_import`](../src/raw/documents.rs) | Reads within the independent byte limit, including unknown-length data; non-regular streams require reliable provider status. Stages privately on a worker. The caller explicitly uses `commit_if_absent` to publish, or drops the stage to discard it. |

The two paths are deliberate choices, not an automatic fallback. A
listed tree file keeps its narrower [positioned-window contract](selected-document-tree.md#read-one-file-from-the-listing);
a listed child is not a new single-document picker result. The
optional pipe-specific cancellation API bounds readiness waiting, not
every possible blocked filesystem write.

The [Android storage guide](https://developer.android.com/training/data-storage/shared/documents-files#examine-metadata)
and [AssetFileDescriptor](https://developer.android.com/reference/android/content/res/AssetFileDescriptor)
explain the distinction between metadata and a descriptor's declared
extent. Existing API 35 ART fixtures exercise null metadata, bounded
unknown-length regular files, declared subranges, reliable imports,
exact-limit EOF, cancellation and no-replace publication as separate
cases. This is not evidence that every provider implementation supports
both paths. The API 26 compatibility selector does not rerun the API
35-only cross-app document fixture.
