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

## App-owned hardware-buffer image import

`CurrentEgl::import_hardware_texture` uses the public
[ANDROID_get_native_client_buffer](https://registry.khronos.org/EGL/extensions/ANDROID/EGL_ANDROID_get_native_client_buffer.txt),
[ANDROID_image_native_buffer](https://registry.khronos.org/EGL/extensions/ANDROID/EGL_ANDROID_image_native_buffer.txt)
and [OES_EGL_image](https://registry.khronos.org/OpenGL/extensions/OES/OES_EGL_image.txt)
contracts. It checks the exact extension tokens and entry points, borrows the
own sampled hardware buffer and current context exclusively, creates the
EGLImage and associated texture, restores the prior texture binding,
and destroys the texture before the EGLImage. There is no Rust-side pixel
copy. Actual GPU/driver cost is not measured. The explicit unsafe producer
ownership contract requires completion of previous CPU/GPU access; callers
may use explicit GPU completion or a native completion fence
rather than inserting an implicit finish on every frame. The [ANDROID_native_fence_sync](https://registry.khronos.org/EGL/extensions/ANDROID/EGL_ANDROID_native_fence_sync.txt) path inserts a fence, flushes, duplicates an independently owned FD and destroys the EGLSync. It does not accept arbitrary foreign descriptors, block for a fence, or silently synchronize every frame. No arbitrary
application buffers or display acquisition are exposed.

The optional emulator fixture fills a private RGBA allocation, imports it,
then reads a single pixel via its own framebuffer. Unavailable extensions
are recorded distinctly rather than claimed as successful GPU import.
The typed `NativeSyncFence` owns an independently closeable descriptor.
The fixture gives a duplicate to its native Looper and checks the original
fence via [public libsync](https://developer.android.com/ndk/reference/group/sync)
after readiness, because readiness alone does not establish success. The
same typed fence is used for CPU unlock and compositor retirement when
those APIs provide a descriptor.

API33+ also exposes a one-shot preferred frame timeline (vsync identity, expected presentation and deadline) through the direct NDK callback. The callback validates its preferred index, copies only these scalars before platform data becomes invalid, and uses the same single generation slot. Timeline values are scheduling predictions, not measured frame rates. The app can explicitly fall back to timestamp-only mode on older releases.

For app-produced `NativeSyncFence` values, `enqueue_sync_wait` queues a
GPU-side dependency via [EGL_KHR_wait_sync](https://registry.khronos.org/EGL/extensions/KHR/EGL_KHR_wait_sync.txt)
with the required EGL and OpenGL ES extensions. The original stays owned
by the caller; only a new duplicate is transferred to EGL. The library
does not perform a client-side wait or infer which allocation the fence
guards. The smoke test queues an app-produced fence dependency and checks
a subsequent native fence; unsupported extensions are explicit.


### Submit compositor damage with an app-owned EGL window

`CurrentEgl::swap_with_damage` accepts up to eight top-left pixel
rectangles and converts them to EGL's bottom-left x/y/width/height layout.
It resolves an advertised KHR or EXT swap-damage extension once per display
token, and falls back to a full swap for a new or resized surface, an empty
list, or no extension. Invalid dimensions or rectangles never trigger a
swap. A failed native swap is not automatically retried.

The app still initializes every pixel in the acquired back buffer. This
describes changes from the previous image to the compositor, not buffer
age, permission to repaint only a patch, or a performance guarantee.
The disposable fixture checks top-left-to-bottom-left geometry, first-frame
full fallback, and real delivery to a private offscreen consumer. It reports
whether the driver extension or full fallback was used.

Sources: [Khronos KHR extension](https://registry.khronos.org/EGL/extensions/KHR/EGL_KHR_swap_buffers_with_damage.txt),
[AOSP EGL implementation](https://android.googlesource.com/platform/frameworks/native/+/510a81f514523c555174f40316887f22838d5e58/opengl/libs/EGL/egl_platform_entries.cpp).


### Plan repairs from native back-buffer age

Before drawing, query `plan_redraw` with the actual difference from the
last submitted image. The planner uses the driver's reported age and a
bounded history of the last four successfully submitted frame differences.
It keeps up to eight rectangles, discards contained duplicates, and asks
for a full redraw for age zero/unknown, resize, insufficient history, a full
update in the relevant history, or rectangle overflow. The repair plan is
for drawing; pass the original difference to `swap_with_damage`.
Call `invalidate_redraw_history` after a native window or pixel-ownership
change the library could not observe. A plain swap also retires history.

Sources: [EXT buffer-age semantics](https://registry.khronos.org/EGL/extensions/EXT/EGL_EXT_buffer_age.txt),
[KHR partial update and separate surface damage](https://registry.khronos.org/EGL/extensions/KHR/EGL_KHR_partial_update.txt).
The planner does not replay GL commands or imply that driver work was reduced.

### Declare the repair region before rendering

Call `begin_partial_redraw` before any clear, draw or other write to the
current window. With a fresh partial plan and a compatible KHR driver, it
declares the repair region once using `eglSetDamageRegionKHR`. A successful
hint requires subsequent drawing to stay inside the returned rectangles;
it is distinct from the original scene delta later passed to the compositor.
Unsupported or preserved-buffer implementations still return the available
repair plan without issuing the hint. Failed swaps do not reopen the
pre-render declaration slot: the app must finish or replace that surface.

Source: [Khronos partial-update preconditions](https://registry.khronos.org/EGL/extensions/KHR/EGL_KHR_partial_update.txt).


### Attribute render timing to one app-owned EGL frame

Enable frame timestamps only on the app's window. The extension is opt-in:
normal swaps do not retrieve an ID or request telemetry. A timestamped
swap gets Android's next frame ID before dispatch but returns its opaque
ticket only after the swap succeeds. Reports expose requested-present,
rendering-complete, latch and present separately, preserving unsupported,
pending, invalid and known native timestamp values. A retired session is
rejected locally; native history can expire. A ticket is not a fence,
proof of physical presentation, or a latency benchmark.

Source: [Khronos Android frame timestamp extension](https://registry.khronos.org/EGL/extensions/ANDROID/EGL_ANDROID_get_frame_timestamps.txt).
The disposable offscreen fixture never requires physical presentation.
It queries a frame if available and checks local retirement behavior.


`compositor_timing` is a separate app-window schedule snapshot from the
same Android extension. Fields are requested only when EGL advertises them:
next composition deadline, nominal interval, and estimated time from
composition to presentation. It does not enable frame telemetry, change a
window's refresh preference, or say that a particular frame was presented.
Offscreen EGL consumers may have no compositor schedule.


### Forgotten hardware-texture handles

The bound context retains its one imported GLES texture and display-owned
EGLImage. Forgetting the Rust guard does not transfer ownership: a second
import returns `OutstandingTexture` until the app reclaims the import with
`reclaim_unclaimed_texture` or unbinds. Unbind deletes the texture name while
its context is still current, then destroys the EGLImage on its own display.
No GL name is deleted from a different current context. Resource release is
not a fence or proof that the buffer can be written again.

The lifetime split follows [EGL 1.5, §2.5.2](https://registry.khronos.org/EGL/specs/eglspec.1.5.pdf)
and [EGL_KHR_image_base](https://registry.khronos.org/EGL/extensions/KHR/EGL_KHR_image_base.txt).
