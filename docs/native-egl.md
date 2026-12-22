# Direct EGL ownership
LutinRS links the public Android `libEGL` ABI directly from Rust. No Java
rendering wrapper or graphics framework is needed. The current scope is ES2
RGBA configurations, app-owned native window or off-screen pbuffer surfaces,
thread-bound contexts, a bound rendering guard, and swap/pixel-size queries.

The default display is process-shared, not an individual RAII allocation:
ordinary drop never calls eglTerminate. Explicit exclusive termination is
unsafe and requires knowing no other Android/third-party renderer uses it.
Context/surface lifetimes borrow that display; window surfaces additionally
borrow the producer exclusively. Callers must coordinate all native producer
access, surface destruction and externally imported GPU resources. Explicit
unbind reports failure; a failed release poisons the context. Do not mutate
EGL ownership via raw handles, and use a dedicated renderer thread.

Sources: [Khronos EGL 1.4 specification](https://registry.khronos.org/EGL/specs/eglspec.1.4.pdf)
sections 3.2, 3.5 and 3.7; [Android NDK stable EGL APIs](https://developer.android.com/ndk/guides/stable_apis#egl).
The installed NDK header prototypes and constants are checked on four ABIs.
The emulator fixture clears and reads back a private pbuffer and exercises
context-binding rejection/rebinding. It does not capture the display or
benchmark real GPU performance. Window-surface rendering and GPU image import
still require device validation/extension work.

## Native frame timing

`NativeFrameTicket` is a one-shot direct NDK Choreographer callback on the
application's current Looper thread. It reports a platform frame timestamp,
not a performance measurement. The single thread-local slot uses an opaque
non-reused generation, no heap allocation per Rust request and no external
application closure on the native callback stack. Dropping a pending
ticket keeps that slot occupied until the OS delivers its (cancelled)
callback, because the NDK does not offer cancellation. This bounds abandoned
posts. The app owns redraw and pacing; no automatic repost occurs.

The public API29 64-bit symbol is resolved once from libandroid. On LP64,
the API24 legacy callback is equivalent in width; on older 32-bit systems
the API returns unavailable rather than converting a truncated time.
Source: [NDK Choreographer reference](https://developer.android.com/ndk/reference/group/choreographer)
and [AOSP Android 15 Choreographer](https://android.googlesource.com/platform/frameworks/native/+/refs/tags/android-security-15.0.0_r10/libs/gui/Choreographer.cpp).
Host slot state tests are independent of timing; the Android fixture requires
actual NDK dispatch on a dedicated Looper and rejects duplicate delivery.
