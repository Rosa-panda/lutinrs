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
