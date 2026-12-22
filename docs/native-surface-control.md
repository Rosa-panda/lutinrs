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
- A future release-fence API must preserve the preceding buffer and
  acquire the compositor's previous-release fence before permitting reuse.
  Until then this API deliberately consumes submitted buffers.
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
lifecycle. The standalone emulator fixture tests completion using a private
synthetic image and never blocks the Activity main thread while waiting.
