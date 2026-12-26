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

## Rust permission observations

`Env::self_visual_media_permissions` reads the platform's image and
video states independently, plus the selected-media state on API
34+. Below API 33 it returns no snapshot. The checks reuse one JNI
method lookup; they are sequential, not atomic. The caller still
needs a fresh MediaStore query to know which items are readable and
must handle permission revocation. In Android compatibility mode,
an apparent full grant can be scoped to only the selected items.
The API neither requests access nor assumes the app opted into the
new policy. The API 35 reselection fixture checks the returned Rust
states before consent and after both real partial choices.

The regular ART fixture separately supplies three distinct synthetic
permission replies via a test ContextWrapper. It verifies field mapping
and call order independently of the real photo flow, where image and
video are both denied. A sentinel exception from the second call must
reach Java unchanged, without a third call or a partially successful
Rust snapshot. This is synthetic ABI coverage, not a real full-image
or video grant.
