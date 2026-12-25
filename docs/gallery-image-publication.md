# Publish an app-owned image to Android shared storage

On Android 10 (API 29) or later, an attached worker can call
`Env::publish_gallery_image(context, name, format, bytes, byte_limit)` with a
live application Context and bytes that the user explicitly chose to export.
Accepts already encoded JPEG, PNG, GIF or WebP; it neither decodes nor
transcodes. No URI or raw storage path is accepted as input.

The library inserts one pending row in `MediaStore.Images.Media` on
`VOLUME_EXTERNAL_PRIMARY` under Pictures, writes using a native file
descriptor, closes both ownership layers, then clears `IS_PENDING` for the
new URI only. It returns the provider URI (not the requested filename or a
grant). Pre-publication failures attempt deletion of that URI, preserving the
original error; process death and failed provider cleanup can leave a pending
record. The API doesn't guarantee indexing time, crash durability or
visibility to an app without suitable access. It does not scan or change
existing media and introduces no storage permission request.

Contracts reviewed:
- [Android shared media: pending publication](https://developer.android.com/training/data-storage/shared/media#toggle-pending-status)
- [Android MediaStore.MediaColumns](https://developer.android.com/reference/android/provider/MediaStore.MediaColumns)
- [AOSP MediaProvider ownership/publication implementation](https://android.googlesource.com/platform/packages/providers/MediaProvider/+/f24cf9963/src/com/android/providers/media/MediaProvider.java)

The API 35 instrumentation fixture generates its own tiny PNG, tests the
size limit before insertion, reads the published row and verifies byte
identity and cleared pending state, then removes that exact row. This is
not an OEM gallery or physical device test.

The separate failure fixture wraps an in-process, unregistered provider via
[ContentResolver.wrap](https://developer.android.com/reference/android/content/ContentResolver#wrap(android.content.ContentProvider)).
It checks open refusal with an independent rollback throwable, a native write
refusal with a read-only descriptor, and a zero-row update after writing.
Only its synthetic URI and its own private fixture files are involved.

For an image already stored in an app-owned regular file, use
`Env::publish_gallery_image_file_range`. Supply an explicit file offset and
length, a byte budget, and reusable scratch. Positioned reads preserve the
source cursor; the caller must keep the source stable until return. Short
source reads are handled incrementally, and premature EOF rolls back. The
[Unix FileExt::read_at contract](https://doc.rust-lang.org/std/os/unix/fs/trait.FileExt.html#tymethod.read_at)
does not use or move the shared cursor. No image-sized buffer or implicit
re-encoding is needed.

### Offer an already-published image

Keep the `PublishedGalleryImage` receipt in memory for a later explicit
Share action. On the app's foreground main thread,
`MainThread::show_published_gallery_image_sharesheet(activity, &receipt)`
uses the publishing package, item URI and original format. It never
re-inserts or reads the file. Only the precise primary-volume image-item
URI is accepted, with no public constructor for caller-supplied URLs.
The Android chooser gets a single read-only SEND attachment. No direct
recipient is chosen, and a saved receipt does not prove continued existence,
accessibility, chooser UI display, or recipient delivery. The separate
private-provider chooser retains its original manifest and path preflight.

The API 35 fixture intercepts two chooser offers of one newly published
synthetic image and checks exact URI, MIME, ClipData and grant flags, without
dispatch. See [Intent.createChooser](https://developer.android.com/reference/android/content/Intent#createChooser(android.content.Intent,java.lang.CharSequence)).

### Choose one Pictures album explicitly

The default helpers still target `Pictures/`. For a visible child album,
construct `GalleryImageTarget::pictures_album("photo.png", "Trip Photos")`
and pass it to `publish_gallery_image_to` or
`publish_gallery_image_file_range_to`. A name is a single visible segment;
hidden names, path separators, controls and overly long names are rejected.
The provider still applies its own storage and naming rules. This support
uses Android's documented [RELATIVE_PATH](https://developer.android.com/reference/android/provider/MediaStore.MediaColumns#RELATIVE_PATH)
hint, not direct filesystem access or an arbitrary output path. API 35
checks both the unchanged default and a Unicode child name on synthetic rows.

### Disposable API 35 system Sharesheet acceptance

The separate CI emulator probe launches the real Sharesheet for a synthetic
animated GIF. It checks a permissionless second UID is denied before any
offer; canceling leaves the same single image and exact bytes. It then
offers the same receipt again and selects only a uniquely labeled fixture
inside Android's resolver window. The fixture validates a temporary read
grant without a write/prefix/persistable grant, exact URI, MIME and GIF
bytes, and stops. No actual recipient, real media, OEM Sharesheet, Android
version other than the CI guest, or physical device is tested.
