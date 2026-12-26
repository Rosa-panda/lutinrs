# Selected-photo reselection acceptance (API 35)

This describes an API 35 CI fixture, not a physical-device result. On
Android 14 and later, the permission category can remain partial even
if the user grants access to a different set of images. Request only
`READ_MEDIA_IMAGES` and `READ_MEDIA_VISUAL_USER_SELECTED` for the
image-only flow. Read live scope and refresh the bounded MediaStore
query after Android delivers the matching result, even when scope is
unchanged. See Android's [reselection guidance](https://developer.android.com/about/versions/14/changes/partial-photo-video-access#handle-media-reselection).

The API 35 smoke check installs the independently signed photo-owner
fixture temporarily to test the no-permission baseline. It requests no permissions and
publishes only two fixed PNG rows under its own identity. It closes the
streams before clearing `IS_PENDING`, and returns only synthetic IDs,
not URIs or grants. Cleanup targets the ledger's row IDs, fixed names,
test path and owner package. The receiver observes the two IDs with no
URI grant and freshly queries only those IDs. The smoke runner requires
different owner and receiver UIDs, exact success receipts, and cleanup
before calling the baseline verified. None of this is production code.

The strict `test_photo_reselection` workflow input installs a separate
test receiver on the API 35 emulator at the end of the run. The
ordinary smoke receiver never declares the two image permissions.
The sender and receiving APKs must have different UIDs. No shell
grants are issued. The driver selects two uniquely identified
synthetic tiles within the system picker. Color checks use disposable
in-memory screenshots and abort on ambiguity; the screenshots are
neither saved nor authoritative for the outcome.

Two distinct generated Rust callbacks must arrive, and the ordinary
bounded MediaStore query must show `{A}` followed by `{A,B}` while
full-image access remains denied and selected-photo access granted.
This proves addition, not replacement. The latest-selection-only
query is not a substitute for the currently readable set. The
exploratory draft run has a separate result summary so a green
overall job alone does not claim that reselection passed.
