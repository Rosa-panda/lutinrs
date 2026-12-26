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

## Query IDs from Rust

On Android 10+, call `Env::visible_visual_media_page` on an attached
worker with the app Context, an image or video collection and a page
size from 1 to 64. Start with no continuation; use the returned token
in the same collection to continue below the last ID. This uses the
primary external volume; it does not enumerate removable storage.
IDs are row identifiers, not a grant or proof that a later open will
succeed. Discard pages and restart after access or catalogue changes.
No cross-page snapshot, latest-selection-only filtering, or file reads
are performed.

Only `_id` is projected. The query uses Android's [Bundle overload and
parameter binding](https://developer.android.com/reference/android/content/ContentResolver#query(android.net.Uri,%20java.lang.String[],%20android.os.Bundle,%20android.os.CancellationSignal)).
The [Android 15 MediaProvider argument resolver](https://android.googlesource.com/platform/packages/providers/MediaProvider/+/refs/tags/android-15.0.0_r1/src/com/android/providers/media/util/DatabaseUtils.java)
translates the structured sort and limit; Rust also enforces its own
row bound and rejects non-descending IDs, even in the lookahead.
The API 35 photo fixture compares actual Rust one-row pages with
a separate SDK query before consent and after both partial selections.

## Detect primary catalogue changes

`Env::primary_media_store_revision` (Android 11+) reads the opaque
MediaStore version, the generation, and the version again using the
[public MediaStore contract](https://developer.android.com/reference/android/provider/MediaStore#getGeneration(android.content.Context,%20java.lang.String)).
An observed epoch change during reading yields a typed error. A newer
generation within the same epoch signals a catalogue change; a new
epoch or generation regression means a full refresh. Neither result
proves whether selected-media access is the same. In particular an
unchanged revision cannot preserve cached permissions or row access.
The isolated API 35 publication fixture compares the JNI reads with
the SDK and checks that a separate owner's publication advances the
catalogue without exposing the new rows to the ungranted app.

## Read an emitted media row

Pass `page.entry(index)` to `Env::read_listed_visual_media_slice`
with the same app Context. Only an emitted row is accepted, not an
arbitrary path, caller-supplied URI, or the lookahead row. Android
rechecks access at the new [read-only asset open](https://developer.android.com/reference/android/content/ContentResolver#openAssetFileDescriptor(android.net.Uri,%20java.lang.String)).
The token is neither a persisted grant nor a handle to an immutable
file. Refresh the listing after permission changes, and handle OS
denials if it changes again.

The provider can supply redacted or transformed bytes. The callback
borrows the finite window only, with positional reads within a supplied
byte budget. Unknown-length non-regular files are unsupported; there
is no streaming fallback or descriptor returned to the caller. The
API 35 fixture compares the two selected synthetic PNGs byte-for-byte
against an independent SDK stream and checks byte-budget refusal and
the untouched byte beyond the requested range.

## Borrow an Android thumbnail

`Env::with_listed_visual_media_thumbnail_rgba` requests a scoped preview
from [ContentResolver.loadThumbnail](https://developer.android.com/reference/android/content/ContentResolver#loadThumbnail(android.net.Uri,%20android.util.Size,%20android.os.CancellationSignal)).
The caller chooses the target size (1–1024 per dimension) and a native
byte budget. Actual dimensions may differ: the
[Android 15 implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/tags/android-15.0.0_r1/core/java/android/content/ContentResolver.java)
uses provider size hints and integer sampling, and may rotate the output.
The budget limits Rust's visible bitmap extent, not the provider's fetch
or decode memory. The callback only sees borrowed software RGBA8888 rows,
without any Rust-side copy or conversion. Other bitmap formats are
rejected rather than silently mapped or converted. This is a fresh
permission-checked request, not a thumbnail store or an original-file open.

The cancellable variant takes a fresh `VisualMediaThumbnailCancellation`
from the same Java VM. Request cancellation on a separate worker:
it may block on Binder. A pre-cancelled request raises the original
Android exception without loading a thumbnail. The live signal is
also passed to the provider/decoder, which can finish before it is
observed. This is not an interruption guarantee for native decoding,
and it cannot interrupt the Rust pixel callback once the framework
has returned. A signal is consumed at most once.

## Query a bounded set of changed visible rows

On Android 11+, capture a lower and upper `PrimaryMediaStoreRevision`
for the same device and app user profile. Construct a
`PrimaryVisualMediaChangeWindow` and pass it to
`Env::primary_visual_media_change_page`. The provider query binds
`generation_modified > lower AND generation_modified <= upper` plus an
exclusive row-ID continuation on later pages. Rust validates each
returned generation and the MediaStore epoch on both sides of the query.
A reset requires a full refresh rather than comparing generations across
epochs. The fixed numeric range is not an atomic view across pages.

The [SDK generation field](https://developer.android.com/reference/android/provider/MediaStore.MediaColumns#GENERATION_MODIFIED)
reports the latest recorded modification, not a history. An item
modified beyond the captured upper bound while paging can move into
the next window. This only lists currently visible rows: it does not
enumerate deletions, discover permission changes, or retain read grants.
Do a normal visibility refresh after changes in app access. The API 35
fixture uses before/after observations around independent publication,
then compares one-row Rust pages with the selected set.

## Read indexed size and dimensions

`Env::listed_visual_media_indexed_size` projects only the SDK's indexed
`_size`, `width`, and `height` from one emitted item. It neither opens
nor decodes the content. Use it to choose a preview strategy, not to
enforce an allocation or file-read bound. Dimensions need not describe
an orientation-adjusted or transformed view. Null and zero dimensions
are unknown; known zero bytes remain zero. The OS checks visibility on
every query, and an absent row is not inferred to have been deleted.

The real API 35 reselection check also verifies the distinction between
visibility and modification. Both fixture images exist before the later
watermark. After the second grant, the separate owner changes one
metadata field on its own synthetic A. A new full query sees A and B,
but the later fixed-generation query returns only A; B only became
visible. A catalogue delta must not be the only refresh after consent.

For a potentially slow provider, use
`Env::read_listed_visual_media_slice_cancellable` with a fresh
`DocumentOpenCancellation` from the same VM. This passes Android's
signal to the read-only asset open. A Java cancellation exception stays
pending. Cancellation can lose to open completion and does not interrupt
positional reads after the callback starts. Request it from a worker.
