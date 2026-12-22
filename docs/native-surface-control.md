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
