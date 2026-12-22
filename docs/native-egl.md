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
