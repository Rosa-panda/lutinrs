# App-owned RGBA producer/consumer

Direct `AImageReader_newWithUsage` and the reader's own native producer
window let an application hand frames from Rust-owned bytes to the Android
buffer queue and borrow the acquired image without a second copy. Tight native strides use one copy; padded rows preserve native padding. The

For synthetic generation or software rendering, `post_rgba_generated` writes
RGBA pixels directly in the locked Android window. It invokes the producer
once per visible pixel in row-major order and does not touch row padding. A
full queue does not invoke the producer. On unwind, the visible buffer is
cleared before Android unlocks/posts it and the private queue fails closed.
The queue deliberately has no API accepting external producer handles,
camera inputs, display capture or other-app content. The safe post path
initializes every visible RGBA byte, rejects invalid dimensions/size and
applies one-in-flight backpressure before attempting a native producer lock.
Android's application-controlled BufferQueue can drop an earlier posted
buffer when multiple frames are pending (the initial emulator fixture
observed a row mismatch with two outstanding posts). To avoid exposing
incorrect FIFO ordering, this interface now requires acquire/release before
another post. The native `maxImages` setting is separate from this lossless
application-side budget.

The image guard owns one exact acquired image and borrows the queue so
the native reader and producer cannot be deleted or reused while a view
exists. Format, crop, plane count, pixel stride, byte row stride and final
visible row length are validated; padding is never read. Native availability
is a normal nonblocking status, but the system may need a producer fence.
For this initial FIFO layer, callers own the worker's scheduling and
consume/discard each received image; no perpetual reader loop. Forgetting a
guard blocks queue reuse rather than reading an invalid image pointer.
Reader deletion follows release of the wrapper's extra producer reference.

References: [NDK Media / ImageReader](https://developer.android.com/ndk/reference/group/media)
and [Android native window locking](https://developer.android.com/ndk/reference/group/a-native-window#ANativeWindow_unlockAndPost), [Android BufferQueue producer source](https://android.googlesource.com/platform/frameworks/native/+/776399cd109d54ed2ac9dfff71a18fbf2a37f5b9/libs/gui/BufferQueueProducer.cpp), [Android 15 AOSP NdkImageReader.cpp](https://android.googlesource.com/platform/frameworks/av/+/refs/tags/android-security-15.0.0_r8/media/ndk/NdkImageReader.cpp).
NDK ABI assertions cover all four targets. Host row-layout tests check
unpadded final rows and exact bounds; the disposable emulator fixture uses
7×5 synthetic byte patterns, verifies single-in-flight backpressure and three frame deliveries in order, including generated pixels,
and reads only this private allocated frame queue. When built with unwind
support, it also aborts a synthetic partial frame and verifies that acquisition
is disabled. No camera or screen data
or real device performance is involved.

## Native readiness without producer polling

Before posting, attach the optional image readiness channel. The public
[AImageReader listener](https://developer.android.com/ndk/reference/struct/a-image-reader-image-listener)
writes only bounded nonblocking app-owned wake bytes. It never acquires an
image, reads pixels, calls an app closure, or changes the single-flight
producer contract. Register a duplicate of the receive descriptor with
your Looper, drain readiness, and try acquiring on the owner thread.
A wake is advisory rather than a frame count. Stopping or dropping the
queue disarms the Rust token and closes the notification channel.
The smoke test requires real wake delivery for private synthetic frames
and verifies explicit close, reattachment, and drop.

### Partial redraw

After a complete baseline frame is acquired and released, use
`post_rgba_damage` to generate only Android's actual redraw rectangle. It
passes an in/out `ARect` through `ANativeWindow_lock`, checks that the
returned rectangle is nonempty, inside the frame and covers the requested
area, and draws every pixel inside the returned rectangle. Android may
expand the request to the whole frame. Pixels outside the returned
rectangle remain from the baseline. A missing baseline or out-of-bounds
request is rejected without invoking the generator.

The fixture compares the complete output after changing a 2×2 area on
a 7×5 private image, verifies that the callback touches exactly the
returned area, and logs how many pixels were redrawn. This measures the
fixture contract, not real-device performance or guaranteed partial work.
See the [NDK native window lock contract](https://developer.android.com/ndk/reference/group/a-native-window#ANativeWindow_lock)
and [AOSP Surface::lock](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/libs/gui/Surface.cpp).

### Metadata and on-demand CPU access

`try_acquire_frame` acquires a native frame, validates its format, full crop
and dimensions, and exposes the producer timestamp without requesting plane
stride or data. Drop it if only metadata was needed, or call `map` for the
checked CPU row view. `try_discard` also avoids projecting metadata when the
caller only needs to consume the next frame. All three paths retain
single-flight ownership and use direct native deletion for release.
This is not asynchronous fence acquisition: the native queue can still
wait for its producer fence. The [NDK plane contract](https://developer.android.com/ndk/reference/group/media#AImage_getPlaneData)
and [Android 15 AImage implementation](https://android.googlesource.com/platform/frameworks/av/+/refs/tags/android-security-15.0.0_r8/media/ndk/NdkImage.cpp)
separate metadata from plane access. Emulator coverage verifies that
metadata-only release and discard free the slot and the next frame still
maps with matching metadata and exact pixels.

### Decode the first image directly into app-owned rows

`NativeImageDecoder` borrows encoded data and uses API30 Android's public
`AImageDecoder`, without a Java Bitmap or Rust staging image. It
selects premultiplied RGBA8888 and retains Android's color-space behavior.
The caller sets an output byte budget, supplies the row stride and storage,
and can borrow only the visible decoded rows. Padding after the last row
is not required. The budget applies to the destination, not to internal
decoder allocations. A native error may leave partial bytes; the API
does not return a decoded view on error. Animation is not advanced.

The emulator fixture decodes a tiny synthetic PNG, checks both rows and
premultiplied alpha, verifies a too-small destination does not get written,
and checks that bytes beyond the permitted span remain unchanged.
See [Android NDK image decoding](https://developer.android.com/ndk/reference/group/image-decoder)
and the [AOSP native library exports](https://android.googlesource.com/platform/frameworks/base/+/adb9ce4ffe87c91cd0cc35ac1d30bc17ce316661/native/graphics/jni/libjnigraphics.map.txt).

### Request straight-alpha RGBA directly from Android

`into_straight_alpha` selects the NDK decoder's native unpremultiplied
output before pixels are written. `DecodedRgba::alpha_mode()` describes
the resulting channel interpretation; the default remains premultiplied.
Android may refuse transforms that require premultiplication, and the
library propagates the native error rather than falling back. The
sequential animation API explicitly retains premultiplied composition.
The emulator compares a half-transparent pixel in both modes, including
opaque neighbors and the original output span canary. See the
[Android NDK straight-alpha contract](https://developer.android.com/ndk/reference/group/image-decoder#aimagedecoder_setunpremultipliedrequired).

### Decode a bounded region without a full Rust output image

`NativeImageDecoder::cropped_from_bytes`, `cropped_from_asset`, and
`cropped_from_file` call `AImageDecoder_setCrop` with a checked by-value
NDK `ARect`. Coordinates use half-open bounds in Android's output
image *after* native sampling. Empty or out-of-bounds crops fail before
native decoding. The original source pixel limit still applies; the
caller byte/stride budget applies to the crop, not the full target.
Android may decode or allocate private intermediates, so this does not
promise region-only decode work inside a codec.

The API 30 contract comes from NDK r27c and
[Android's image-decoder reference](https://developer.android.com/ndk/reference/group/image-decoder#aimagedecoder_setcrop).
The [AOSP ImageDecoder implementation](https://android.googlesource.com/platform/frameworks/base/+/android14-qpr2-release/libs/hwui/hwui/ImageDecoder.cpp)
validates the crop against target geometry and derives its output
dimensions from the crop. The emulator fixture verifies distinct
coordinate-dependent pixels, padded stride and a tail canary, source
budget rejection, and the crop coordinate system after native sampling.

### Decode dependent animation frames into one borrowed span

`NativeImageDecoder::into_animation` resolves the API 31 NDK animation
symbols as a group and uses one exclusive caller pixel span for the entire
cursor. The next frame cannot overwrite a view still borrowed by Rust.
Each succeeding frame is advanced and decoded exactly once so the
platform always sees the correct predecessor. The NDK still owns the
optional scratch copy for restore-previous disposal. Duration and repeat
count come from Android; ending does not loop automatically. Native
failures stop the cursor until an explicit successful rewind.

The design follows the
[NDK decoder's frame advancement and buffer contract](https://developer.android.com/ndk/reference/group/image-decoder#aimagedecoder_advanceframe)
and [AOSP native animation entry points](https://android.googlesource.com/platform/frameworks/base/+/android14-qpr2-release/native/graphics/jni/imagedecoder.cpp).
The emulator fixture uses three synthetic GIF frames, two partial updates,
an actual restore-previous disposal operation, distinct delays, a fixed
padded output stride, saturating end, and explicit rewind.

### Stream app-owned RGBA to PNG, JPEG, or WebP

`encode_native_png` uses the public API30 Android bitmap compressor on
premultiplied sRGB RGBA8888 supplied by the app. It checks complete source
rows, including stride padding, and streams compressed bytes directly
to the caller's `Write` sink. The output cap is checked before each
chunk reaches the sink. Writer errors remain distinguishable from native
encoder errors, and a writer panic resumes after the native call returns.
The inputs and writer remain alive for the synchronous call.

A generic writer can contain partial output after an error. To publish a
file only after complete encoding, pass a private `AtomicAppFile` as
the writer and commit it only on success. The disposable fixture verifies
budget enforcement, a propagated write failure, and a native PNG round
trip with exact premultiplied pixels. See [AndroidBitmap_compress](https://developer.android.com/ndk/reference/group/bitmap#AndroidBitmap_compress)
and the [Android sRGB data space](https://developer.android.com/ndk/reference/group/a-data-space#ADATASPACE_SRGB).

`encode_native_image` extends the same stream with JPEG and explicit lossy
and lossless WebP. Levels are checked at construction (0–100); the lossless
level controls compression effort, not quality, and lossy WebP at 100 is
still lossy. JPEG does not carry alpha: the bridge rejects non-opaque
visible pixels before the native encoder can write anything, without
examining row padding or allocating a copy. PNG and WebP keep the
premultiplied input contract. Lossless WebP does not promise to preserve
arbitrary channel bits through premultiply/unpremultiply conversions.

The ABI is checked against NDK r27c `android/bitmap.h`. Compare the
[AOSP bitmap compressor implementation](https://android.googlesource.com/platform/frameworks/base/+/44caf0e/libs/hwui/apex/android_bitmap.cpp)
and [Skia's NDK stream adapter](https://android.googlesource.com/platform/external/skia/+/c287b4d389/src/ports/SkImageEncoder_NDK.cpp).
The emulator fixture distinguishes JPEG, WebP VP8 and VP8L bitstreams,
checks JPEG rejects alpha without output, uses a color tolerance for
lossy modes, and checks the lossless premultiplied transparency fixture.
No encoding-throughput or compression-ratio claim is made.

### Decode an APK image without reading it into Rust first

Open a bundled asset and pass its mutable guard to
`NativeImageDecoder::from_asset`. The bridge rewinds it before using
the NDK's native `AAsset` stream without requesting a whole encoded-byte
buffer or APK mapping from Rust. The asset cannot be used concurrently while
the decoder borrows it. Its cursor after decoding is unspecified; seek it
before reusing. The caller retains ownership and can read it again after
dropping the decoder. The same checked output size and stride apply.

The fixture packages one synthetic PNG twice as a stored and a deflated
APK entry and verifies both decoders produce identical premultiplied rows.
See the [NDK asset decoder contract](https://developer.android.com/ndk/reference/group/image-decoder#AImageDecoder_createFromAAsset)
and the [AOSP asset stream adapter](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/native/graphics/jni/imagedecoder.cpp).


### Codec-selected thumbnail size

`NativeImageDecoder::sampled_from_bytes` and `sampled_from_asset` ask the
Android NDK for its efficient dimensions at a requested sample ratio, then
configure that target before decoding. A checked source-pixel ceiling is
independent of the caller's output-byte and stride budget. The constructor
fails without yielding a decoder if the source, target, or budget is invalid.
Full-size decoding remains unchanged; sampled dimensions can round for the
codec and there is no Rust-side full-size image or resize pass. This does not
bound native codec working memory or claim savings for every encoding.

See [Android NDK image decoder sampling](https://developer.android.com/ndk/reference/group/image-decoder#aimagedecoder_computesampledsize).


### Explicit sRGB output

If the caller needs portable sRGB pixels (for example for `encode_native_png`),
call `decoder.into_srgb()` before decoding. Android handles the conversion
from the encoded image's color space. The decoded view identifies an explicit
sRGB request separately from Android's default, whose pixel data must not be
assumed to be sRGB. The synthetic linear PNG fixture checks the conversion
rather than only checking whether Android accepted the setting. See the
[NDK dataspace contract](https://developer.android.com/ndk/reference/group/image-decoder#aimagedecoder_setdataspace).


### Direct app-file decode

`NativeImageDecoder::from_file` and `sampled_from_file` stream a readable,
seekable regular file through the public `AImageDecoder_createFromFd` interface.
They rewind the input, then borrow it until the decoder drops. The input
offset after decoding is unspecified. Neither method closes the caller's
descriptor or copies all encoded bytes into a Rust buffer. Cloned descriptors
can share an offset, so keep other reads/seeks and writers out of that interval.
This complements atomic local PNG publication: commit first, then open the
published entry as a fresh reader. See the [NDK file-source contract](https://developer.android.com/ndk/reference/group/image-decoder#aimagedecoder_createfromfd).


### Latest-frame preview

The default `AppRgbaQueue::new` keeps the lossless single-submission contract.
For a preview where stale frames are disposable, `new_latest` permits two
pending complete submissions, rejects the third before invoking its generator,
and consumes the newest through `AImageReader_acquireLatestImage`. Android
may coalesce older frames; Rust does not promise the exact number still in
Android's queue or a bounded fence-wait duration. At least two acquisition
slots are kept and no Rust image can remain live during acquisition. Preview
mode does not accept damage writes, whose baseline is verified on the lossless
path only. See the [NDK newest-image contract](https://developer.android.com/ndk/reference/group/media#aimagereader_acquirelatestimage).


### Color tags on unconverted native RGBA buffers

On API 28+ the queue can set and read its own producer's color tag using
`ANativeWindow_setBuffersDataSpace` and `ANativeWindow_getBuffersDataSpace`.
The queue must be drained, and a tag change requires a new complete frame before
accepting damage. The app must write bytes in the matching color space; setting
a tag does not convert them. For its own submissions, the queue retains the
explicitly selected producer tag as separate Rust provenance metadata.

On API 34+ `reported_color_tag` returns what `AImage_getDataSpace` reports
for the acquired image, without CPU mapping. It is not proof that Android
preserved the producer tag in this getter. For example, the [Android 15 AImage
implementation](https://android.googlesource.com/platform/frameworks/av/+/refs/tags/android-15.0.0_r1/media/ndk/NdkImage.cpp)
derives the reported value from the reader's public format. An unavailable
symbol returns an error rather than an invented or presumed value.

### Separate consumer default from producer and image metadata

On API34+, `AppRgbaQueue::consumer_default_color_tag` directly queries
the retained native window through
[ANativeWindow_getBuffersDefaultDataSpace](https://developer.android.com/ndk/reference/group/a-native-window#anativewindow_getbuffersdefaultdataspace).
[AOSP native window](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/main/libs/nativewindow/ANativeWindow.cpp)
queries a separate field from the producer's current tag. The library
does not infer the default from the frame, force a consumer dataspace,
or convert pixel bytes. Android 15's
[image reader constructor](https://android.googlesource.com/platform/frameworks/av/+/refs/tags/android-security-15.0.0_r8/media/ndk/NdkImageReader.cpp)
can normalize a supplied format/dataspace pair through its public image
format rather than preserve the requested tag. This library reports
the value queried from the queue and does not pretend a requested tag
became the consumer default.

The disposable image test queries the native default before and after
two distinct producer tags, then checks the usual app-owned synthetic
pixel bytes and separate per-image report. This is not a color conversion
or physical display test.


### Read native RGBA_F16 into aligned caller storage

`into_f16` selects the NDK half-float format without creating a Rust
RGBA8 image and converting it afterward. It rechecks the original output
budget and adopts a new type for eight-byte pixels. The receiver lends
aligned u64 storage; stride is still bytes. Visible rows and channel bits
exclude padding. Explicit sRGB or straight-alpha settings are retained
only if Android accepts them for F16. No HDR conversion or wide-gamut
accuracy is claimed from the ordinary synthetic PNG fixture.

Compare the [NDK bitmap format](https://developer.android.com/ndk/reference/group/bitmap)
and [AOSP image-decoder configuration](https://android.googlesource.com/platform/frameworks/base/+/master/native/graphics/jni/imagedecoder.cpp).
The Android smoke fixture verifies native half-float bits for red/blue
pixels, alpha, stride refusal without mutation and an output canary.


`into_target_space` distinguishes native defaults, explicit sRGB and
Display P3. The F16 decoder also supports extended linear sRGB
(scRGB linear); a byte-output decoder rejects that choice rather than
implying it can keep extended values. Data-space preferences are passed
to the Android decoder, not marked onto unchanged output. The fixture
compares several transformed channel values from a small linear asset.
These tests do not validate HDR displays or a whole color profile.

See [Android data-space constants and transfer semantics](https://developer.android.com/ndk/reference/group/a-data-space)
and the [native Android ImageDecoder configuration implementation](https://android.googlesource.com/platform/frameworks/base/+/master/native/graphics/jni/imagedecoder.cpp).


### Native packed 10-bit RGB and 2-bit alpha

`into_rgba10` uses Android's RGBA_1010102 decoder output and returns a
separate packed view into aligned caller u32 rows. The low 10 bits are red,
then green and blue, and the top two bits hold alpha. This uses four bytes
per pixel but never implies full-resolution alpha, a floating range,
or all codec capabilities. Android format refusal is an error rather
than a fallback mislabeled RGB10.

See [Android's API 33 packed pixel contract](https://developer.android.com/reference/android/graphics/Bitmap.Config#RGBA_1010102)
and the [native decoder format selection](https://android.googlesource.com/platform/frameworks/base/+/master/native/graphics/jni/imagedecoder.cpp).
The emulator fixture uses known opaque colors, validates the byte budget
before dispatch, and checks packed rows if the native codec accepts them.
For this PNG an Android codec can return INVALID_CONVERSION even after
accepting the target-format configuration. That result is recorded
separately when the caller buffer stays unchanged; it is not evidence
of packed output and the library does not fall back silently.


### Stream normalized linear F16 as native PNG16

`encode_native_linear_png16` takes aligned RGBA_F16 words in normalized
linear sRGB. It checks visible binary16 channels are finite, nonnegative,
at most one and premultiplied. Row padding is excluded from the scan.
Android encodes the original rows; Rust does not build an intermediate
8-bit image. A fixed 25-byte buffered prefix verifies the native PNG
signature and 16-bit IHDR before forwarding any bytes to the caller.
The existing encoded output budget and writer error handling still apply.

Compare [NDK bitmap compression](https://developer.android.com/ndk/reference/group/bitmap#androidbitmap_compress)
and [Skia's native PNG encoder](https://skia.googlesource.com/skia/+/786d3a4bb792/src/encode/SkPngEncoderImpl.cpp).
The synthetic fixture compares a low-intensity half-float sample after
native PNG16 encoding and decoding. The API does not preserve arbitrary
HDR values, which normalized PNG16 cannot store.


The runnable fixture also composes the native PNG16 stream with
`SealedAppMemory::try_generate` and the private Binder descriptor path.
A bounded slice writer fills unpublished anonymous pages, the publisher
seals and retains only the encoded prefix, and only a duplicate
descriptor travels through Binder. The receiver verifies the seals,
maps the same bytes and borrows that view for native decoding, without
an intermediate Rust encoded buffer or a Binder byte payload. This
describes ownership, not zero-copy behavior inside the platform codec.


### Decode directly into an app-owned CPU-locked hardware buffer

`decode_into_hardware` accepts the existing exclusive `HardwareWrite`
guard for a matching RGBA8888 allocation. The decoder checks width,
height, format and the actual native packed stride against the caller's
output budget. It writes straight to the locked pixels; there is no Rust
upload buffer. A native failure may leave partial output: do not publish
it. The app still owns unlocking, optional release-fence handling, and
GPU synchronization. No camera, display capture or GPU speed is inferred.

See [the public NDK CPU lock ABI](https://developer.android.com/ndk/reference/group/a-hardware-buffer)
and [the NDK image decoder's stride and buffer contract](https://developer.android.com/ndk/reference/group/image-decoder#aimagedecoder_decodeimage).
The emulator fixture tests incompatible destination rejection and exact
CPU-visible native pixels after unlocking a fresh, app-private allocation.


### Convert native YUV420 views into bounded RGBA rows

`Yuv420View::convert_rgba_into` takes an explicit BT.601 or BT.709
limited-range matrix, uses fixed-point scales with saturation at the
output, and writes opaque RGBA to caller-owned strided storage. Odd
crop origins preserve chroma phase; each transformed chroma pair is
reused for its adjacent luma samples. Plane padding is never read and
output padding is never written. The operation does not infer a matrix,
perform HDR tone mapping, or guarantee color-profile matching.

The plane rules follow [Android YUV_420_888](https://developer.android.com/reference/android/graphics/ImageFormat#YUV_420_888),
with the limited-range matrices cross-checked against
[libyuv's documented row matrices](https://chromium.googlesource.com/libyuv/libyuv/+/refs/heads/main/source/row_common.cc).
Host tests cover odd crops and padding; the Android fixture converts the
actual private image decoded from synthetic AVC and compares sampled
RGBA against independent floating-point equations. No camera or speed claim.


An uninitialized destination is also supported. A successful
`ConvertedYuvRgba` exposes only initialized visible rows, never native
padding. The Android adapter takes an exact RGBA8888 `HardwareWrite`
lock, so converting a borrowed app YUV frame does not require an
intermediate RGBA allocation or a copy into the gralloc buffer. The app
owns unlock and fence handling. The virtual AVC fixture compares rows
in the actual converted and CPU-unlocked hardware buffer.

### Stop waiting for an app YUV frame without losing its producer dependency

`PendingYuvFrame::wait_into_ready_cancellable` waits on a worker for
the acquired producer sync file alongside an app-owned cancellation
counter. A fence-less frame is already ready and needs no wait. When
both descriptors are ready in the same poll, cancellation wins. It
returns the original pending slot, with the same fence; it does not
drain the event counter or expose planes. A timeout or fence error also
returns the unpromoted slot. The app may retry or release the untouched
slot with its original dependency. Only the exact successful native
status promotes a fenced frame; readiness itself is not success.

The API 35 fixture queues a synthetic image with a real producer fence,
cancels once, checks the original descriptor is still owned, clears
the event counter, and validates the original YUV samples after signal.
It opens no camera and reads no third-party image.

See the [Android NDK async acquisition and release contract](https://developer.android.com/ndk/reference/group/media#AImageReader_acquireNextImageAsync)
and [Linux eventfd readiness](https://man7.org/linux/man-pages/man2/eventfd.2.html).


### Inspect an encoded source before pixel decode

`probe_native_image_source_header(bytes, max_source_pixels)` invokes the
public API 30 NDK parser and copies out the MIME, default output geometry,
bitmap format, first-frame alpha classification and exact default Android
dataspace. No pixel output is configured or decoded. The returned MIME is
owned; no source borrow or decoder handle escapes. Dimensions are the
decoder's default output dimensions before scaling and cropping; Android
[applies encoded EXIF orientation](https://github.com/aosp-mirror/platform_frameworks_base/blob/android-15.0.0_r1/libs/hwui/hwui/ImageDecoder.cpp#L197-L210),
so the logical size is not necessarily the raw stored size.
Possible alpha describes only the first frame; an unknown dataspace stays
unknown, and an output-format code does not identify the encoded format.

The size bound rejects oversized declared geometry after Android parses the
header; it does not budget the native parser itself. See the
[public NDK header contract](https://developer.android.com/ndk/reference/group/image-decoder)
and [AOSP's SkCodec-backed getters](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/native/graphics/jni/imagedecoder.cpp).
The Android fixture checks a disposable transparent PNG and opaque JPEG
with different output geometry, plus budget rejection without pixel output.


When the next step is decoding, use `NativeImageSource::open`, consult
`header()`, then move it into `into_rgba` or `into_sampled_rgba`. This
avoids creating a second decoder just to inspect the first. The same
thread-affine handle retains its input borrow until it is dropped; any
failed configuration consumes and releases it. A source inspection does
not guarantee output space: the RGBA layout checks its separate byte budget,
and sampled output can impose a stricter full-source pixel limit. The
Android fixture decodes one exact cropped pixel after header inspection
and separately checks both budget-refusal paths. The same non-square JPEG
with EXIF orientation 1 vs. 6 checks the logical header and output sizes.
A successful header read does not guarantee a complete pixel decode.

### Opt in to encoded animation-frame metadata

`NativeImageAnimation::next_frame_with_metadata` yields the same composited
frame together with its source canvas dimensions, encoded update rectangle,
disposal mode, blend mode and potential alpha in the new rectangle.
Rectangles use half-open original encoded coordinates, even if the decoder
output is scaled. The rectangle is not the dirty region of the composited
output: restoring the previous frame can change other pixels too. The
decoder still manages frame dependencies and disposal. Ordinary
`next_frame` does not require the metadata symbols or make those calls.

[NDK animation metadata](https://developer.android.com/ndk/reference/group/image-decoder#aimagedecoderframeinfo_getframerect)
and [AOSP's SkCodec frame-info implementation](https://android.googlesource.com/platform/frameworks/base/+/android14-qpr2-release/native/graphics/jni/imagedecoder.cpp)
define the struct and policy values. Four installed NDK ABIs are compiled
against those getters. A synthetic API 35 GIF checks the full source canvas,
two exact subrectangles and prior-frame disposal against known composite pixels.

`NativeImageAnimation::next_frame_with_source_damage` also returns up to
two conservative source-coordinate regions. It reports the previous frame
rectangle if Android restores it to background or previous state, plus the
new frame rectangle. Two distant regions stay separate, so the consumer
isn't forced to repaint the area between them. The first read, rewind,
a switch from regular decoding, or a policy the library doesn't recognize
uses the complete encoded canvas. This is useful for a consumer reusing
the immediately preceding image; if a consumer skips a presented frame it
must accumulate the skipped regions or refresh its complete image.
Any conversion to output coordinates must account for scaling, filtering,
crop and orientation. The library does not skip Android's native decoding
or promise exact pixel damage or performance gains.

### Optional native producer preallocation hint

After choosing buffer geometry and before the first draw,
`NativeWindow::hint_preallocate_buffers` can request Android's API 30+
producer preallocation for the app's exclusively owned Surface. The
admission cap is visible pixels per buffer, not native memory or queue
depth. This is a possibly blocking void platform hint, not a guarantee
that buffers exist, a frame has been generated, or rendering is faster.
No request is sent when the cap is too small or the public symbol missing.

[Android NDK producer preallocation contract](https://developer.android.com/ndk/reference/group/a-native-window#anativewindow_tryallocatebuffers)
and the [AOSP public ABI](https://android.googlesource.com/platform/frameworks/native/+/refs/tags/android-security-15.0.0_r13/libs/nativewindow/libnativewindow.map.txt)
place the call at API 30. API 35 uses a tiny app-owned ImageReader,
checks refusal and acceptance without changed geometry or an extra
frame, then independently verifies pixels from the ordinary producer.
