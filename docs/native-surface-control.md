# App-owned native SurfaceControl

The public Android NDK SurfaceControl ABI (API 29+) is the native
composition extension seam for an application's own child layer.
LutinRS resolves the optional symbols from libandroid at runtime,
retains the application's window lifetime through an exclusive Rust
borrow, and manages the child and transaction resources directly in Rust.

- Submit an app-allocated GPU-sampled hardware buffer and optionally
  transfer its acquire fence. A pre-submit error returns both resources.
- One transaction can be outstanding; the callback exposes an atomic
  completion status, not native callback storage or unrestricted stats.
- Explicit close hides and detaches only the owned child; Drop performs
  best-effort cleanup. Neither close nor transaction completion implies
  that the displayed buffer can be written again.
- After replacing a buffer, `take_previous_release` may return the old
  app buffer and the independently owned compositor release fence. The
  current buffer cannot be returned. When completion has no unambiguous
  fence descriptor, the wrapper does not expose the old buffer for reuse.
- The fence may still be pending. The public NDK libsync-backed
  `release_status` distinguishes a signaled fence from an error or an
  unknown state, without waiting. Verify successful completion before
  calling `into_released_buffer`, or use `try_reclaim` to perform that
  check and retain the buffer and fence on non-success. Transaction completion alone does not
  prove that the compositor has released the buffer. If the app submitted
  the same allocation through other native APIs, it also owns those
  synchronization obligations.
- This is not display capture or access to another application's layers.
  It does not expose compositor internals or private service interfaces.

The safety contract requires exclusive ownership of app-controlled
buffers, with no concurrent writers. Any acquire fence must describe
the exact submitted buffer. Device support and compositor behavior
remain runtime conditions.

References: [Android NDK native activity / SurfaceControl](https://developer.android.com/ndk/reference/group/native-activity)
and [AOSP implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android11-d1-s1-release/native/android/surface_control.cpp).
The ABI check compares the actual NDK header on four architectures.
This wrapper does not claim a zero-copy performance measurement or
physical-device verification.

For an Activity callback loop, `from_owned_window` moves a retained producer
into the layer. Close or drop it before returning from the matching window
destruction callback; a retained reference does not extend Android's surface
lifecycle. The standalone emulator fixture drives two private synthetic buffers over
main-thread Choreographer callbacks. It requires first and replacement
transaction completion. Without a real release descriptor the fixture
retains the conservative no-reuse path. With a descriptor it checks for
successful libsync signal without blocking, verifies allocation identity,
rewrites only that private old allocation, and requires completion from
its third submission. This is correctness validation, not a measured
allocation or frame-time speedup.

The release callback reads only the private child entry from the documented
NDK transaction stats. It does not persist the framework stats pointer or
consume a fence belonging to a different layer. This is one-generation
retirement, not a queue or buffer pool. Take a release token before submitting
a later replacement, otherwise the retired reference is dropped.

### Tag an app transaction with its Android frame timeline

On API 33+, request a preferred `NativeFrameTicket` and consume it with
`try_take_presentation_target`. The returned one-shot target comes from a
real native Choreographer callback, not an arbitrary application integer.
Pass it to `AppSurfaceLayer::submit_for_timeline` with the same buffer and
acquire-fence ownership rules as a normal submit. Failure returns the
buffer and fence; a retry needs a fresh target. On older systems the
ordinary submission path remains available.

The independent app fixture tags the replacement transaction and checks
that it completes, with the existing guarded release/reuse checks. Android
may ignore a stale target. Completion is not a measurement of the display
timestamp or proof of hitting a deadline. See the [public NDK timeline
contract](https://developer.android.com/ndk/reference/group/native-activity#ASurfaceTransaction_setFrameTimeline).

### Observe latch and presentation evidence

`submit_observed` opts one transaction into a report with the NDK's latch
timestamp and, if Android provides one, an owned present sync fence.
`take_presentation_report` takes it once across clones after the completion
callback. A latch timestamp describes the Android framework latch, not the
display time. A usable present fence must signal successfully; an absent
descriptor is not presentation evidence. Neither is permission to reuse
the frame: use the separate release fence for its previous buffer.

The fixture queries only completion-time data for its own replacement
transaction, after checking completion. It requires the reported latch
and either a successful present-fence signal or an explicit unavailable
result. See the [NDK present fence contract](https://developer.android.com/ndk/reference/group/native-activity#ASurfaceTransactionStats_getPresentFenceFd).


## Replacement buffer damage (API 29+)

`AppSurfaceLayer::submit_damaged` passes one to eight nonempty buffer-pixel
rectangles to `ASurfaceTransaction_setDamageRegion` in the same transaction
as the app's buffer and optional timeline target. Coordinates are top-left
buffer pixels, not EGL's bottom-left convention. Rectangles are borrowed only
for the call; no heap allocation for the Rust region and no Java trampoline.
The explicit path rejects first frames, format or dimension changes, and
out-of-bounds rectangles before native dispatch or fence transfer. Ordinary
submission (before any partial update) leaves Android's default intact.
After any partial submission, ordinary submissions explicitly mark the
whole incoming buffer on every frame. AOSP can retain a layer's damage
region; using the current dimensions avoids carrying a smaller region
across an ordinary resize. The API 35 runtime test did not get completion
on the reused-buffer fixture using an empty native reset region. We do not
use that convention here or send zero-length rectangle arrays.

Damage describes **all** differences from the last submitted image, not the
last contents of a recycled allocation; the incoming buffer must be fully
initialized and synchronized. Completion confirms the native transaction
finished, not that fewer pixels were composed or an FPS improvement.

References: [public NDK transaction API](https://developer.android.com/ndk/reference/group/native-activity#ASurfaceTransaction_setDamageRegion),
[Android 10 NDK reset implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/android10-gsi/native/android/surface_control.cpp),
[AOSP native region union and empty-region behavior](https://android.googlesource.com/platform/frameworks/base/+/b2a805df9f44/native/android/surface_control.cpp),
[SurfaceFlinger layer state](https://android.googlesource.com/platform/frameworks/native/+/aedcfe8397afed5eb5f823e5fe40b7cbf3c1c908/services/surfaceflinger/BufferStateLayer.cpp),
[AOSP buffer queue coordinate conventions](https://android.googlesource.com/platform/frameworks/native/+/master/libs/gui/Surface.cpp),
[AndroidX previous-buffer contract](https://android.googlesource.com/platform/frameworks/support/+/ca605bb8252537ca981b60ec9d6ea341d7a9512c/graphics/graphics-core/src/main/java/androidx/graphics/surface/SurfaceControlCompat.kt).


### Set an app child layer's rotation with its buffer

`submit_rotated` uses the public API 31 buffer transform in the same
SurfaceControl transaction as the fully initialized app buffer. A later
ordinary submission restores the identity transform. The bridge rejects
a partial-damage comparison following a rotated frame: it requires an
unrotated full baseline again. Transform availability and the partial
damage restriction are checked before handing Android any fence.
This attaches a transform; it does not rotate CPU pixels, adjust a camera
sensor, mirror an image, or change the physical display.

Sources: [native transform declaration](https://developer.android.com/ndk/reference/group/native-activity#ASurfaceTransaction_setBufferTransform),
[AOSP SurfaceControl transaction binding](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/native/android/surface_control.cpp).


### Color interpretation travels with the hardware buffer

`submit_styled` can tag an app-owned layer buffer with a declared color space
alongside the rotation and frame timeline in one transaction. The ordinary
path returns both to their NDK defaults (identity and sRGB); it does not
leave a previous non-sRGB override behind. A partial-damage submission
requires an ordinary full baseline again after such a change. The native
setter is API 29, resolved independently of the API 31 transform. All symbol
and style validation occurs before the acquire fence is transferred.

Source: [public SurfaceControl color tagging](https://developer.android.com/ndk/reference/group/native-activity#ASurfaceTransaction_setBufferDataSpace).
The private emulator fixture transitions from a rotated default-color frame
to an unrotated Display P3-tagged frame, rejects partial updates until a full
default-style frame, and waits for all transactions to complete.
This describes the supplied pixels; it neither converts the buffer in Rust
nor establishes physical display gamut or HDR performance.


### Atomic child placement

`submit_placed` adds app child position and scale (API 31) to the same
transaction as the hardware buffer, rotation, color interpretation and
optional frame timeline. Parent-local position uses exact NDK integer
coordinates and scale uses positive finite floats. Unchanged components
are omitted. A normal full submission restores origin and unit scale;
partial updates require an ordinary baseline after a non-default placement.
These operations do not resample source pixels in Rust or alter another
window or the physical display mode.

Source: [NDK position and scale](https://developer.android.com/ndk/reference/group/native-activity#ASurfaceTransaction_setPosition)
and [AOSP transaction implementation](https://android.googlesource.com/platform/frameworks/base/+/refs/heads/main/native/android/surface_control.cpp).


### Layer-wide premultiplied opacity

`submit_composition` also accepts an explicit normalized alpha multiplier
using public API-29 `ASurfaceTransaction_setBufferAlpha`. The input pixels
must already use premultiplied alpha. The same complete transaction contains
the app buffer and its style/placement. Ordinary submission restores full
opacity; partial hints require a new ordinary full baseline after a fade.
The fixture verifies half-opacity and restoration transactions complete but
does not claim to measure display blending or acquire any screen pixels.

Source: [NDK buffer alpha contract](https://developer.android.com/ndk/reference/group/native-activity#ASurfaceTransaction_setBufferAlpha).
