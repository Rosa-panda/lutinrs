# Selected-photo reselection acceptance (API 35)

This is a test-fixture plan, not a completed Android runtime check. On
Android 14 and later, the permission category can remain partial even
if the user grants access to a different set of images. Request only
`READ_MEDIA_IMAGES` and `READ_MEDIA_VISUAL_USER_SELECTED` for the
image-only flow. Read live scope and refresh the bounded MediaStore
query after Android delivers the matching result, even when scope is
unchanged. See Android's [reselection guidance](https://developer.android.com/about/versions/14/changes/partial-photo-video-access#handle-media-reselection).

The independently signed photo-owner fixture is packaged in CI but not
installed by the default smoke check. It requests no permissions and
publishes only two fixed PNG rows under its own identity. It closes the
streams before clearing `IS_PENDING`, and returns only synthetic IDs,
not URIs or grants. Cleanup targets the ledger's row IDs, fixed names,
test path and owner package. None of this is production code.

The future runtime check must use an isolated API 35 emulator and a
receiving package with a distinct UID. Start with no visibility of
either row. Exercise two real, explicit system selections via the
generated Rust Activity callback, check the expected distinct request
codes, and run fresh ID-only queries off the main thread. Both outcomes
must still be partial, with different expected visible ID sets. Do
not use shell grants, synthetic callbacks, shared ownership or any
personal images as substitutes for the permission flow.
