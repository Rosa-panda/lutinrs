# Zero-copy subviews of app-owned YUV420

`Yuv420View::subcrop` accepts a nonempty absolute rectangle within the
current view, with exclusive right and bottom edges. The nested view
borrows the existing planes and preserves the original full-resolution
coordinate phase. A chroma cell begins at floor(luma / 2) on each axis;
using a new origin for an odd crop would select the wrong samples. The
view stays tied to the app-owned source's lifetime and synchronization.
No scaling, color inference, new allocation, or GPU work occurs in making
the view. Convert only the tile into caller memory or a matching
CPU-write-locked RGBA hardware buffer.

Sources: [NDK AImage crop and plane API](https://developer.android.com/ndk/reference/group/media),
[Android YUV_420_888 plane contract](https://developer.android.com/reference/android/graphics/ImageFormat#YUV_420_888),
and [libyuv crop-before-convert design](https://chromium.googlesource.com/libyuv/libyuv/+/879502a1f266049bb75e95220979be2d49ce9dda/docs/rotation.md).
The Linux fixture uses nonuniform, strided chroma to detect shifted phase
across nested subviews. The API 35 fixture decodes synthetic AVC into an
app image and compares a 5-by-4 directly converted hardware-buffer tile
to the corresponding portion of independently converted whole-frame
output; no device throughput or performance claim is made.
