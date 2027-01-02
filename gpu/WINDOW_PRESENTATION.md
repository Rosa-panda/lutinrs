# Native presentation integration

This is application-owned drawing, not a window manager. It uses the native
Win32/Android Vulkan WSI and Apple Metal CAMetalLayer pathways. The initial
presentation implementation is synchronous, with one outstanding drawable at a
time. No window discovery or background screen access, browser or graphics dependency.
Window runtime, Android and Apple integration still require local verification.

## Common entry

`NativeDevice::open_window(&window, AdapterChoice::Default)` returns the
persistent device and its `SurfaceSession<NativeWindowSurface>`.

In the application itself, include the ordinary consumer from
`gpu/examples/support/window_triangle.rs`. It creates typed shaders, vertex
buffer and graph pipeline. It draws directly to the acquired drawable when
admitted, otherwise creates a matching offscreen target and copies it. It uses only public APIs. Typical usage is:

```rust,ignore
let (device, session) = NativeDevice::open_window(&window, AdapterChoice::Default)?;
let mut presenter = TrianglePresenter::new(device, session)?;
// In each app-owned render callback, positive physical pixel dimensions:
presenter.draw(pixel_extent, [0.15, 0.2, 0.3, 1.0])?;
```

This is an ordinary triangle consumer for local rendering, not a complete
application scaffold. It is shared by the Windows example; on mobile the caller
integrates its own NativeActivity or UIView/CAMetalLayer owner.

## Windows

Run locally `cargo run -p lutinrs-gpu --example win32_present`. The example
creates its own HWND, pumps only its own window messages, exits when its window
closes, suspends on minimization and recreates surface/target when necessary.
Application owner remains on the creating thread.

## Android lifecycle

1. In your own app's native-window-created callback, retain the provided
   `NonNull<c_void>` with unsafe `AndroidWindow::retain_app_window`. This is
   the only platform pointer boundary; pointer must be live, app owned, and
   not already used by another graphics producer.
2. Open the device/session and presenter. Use `window.client_extent()` to obtain
   positive pixel dimensions in your render loop. No Java bridge is required by
   this crate. The Vulkan swapchain determines actual render target extent.
3. On minimized or unavailable drawable, suspend and retry configuration when
   positive dimensions return. On actual window destruction, stop rendering
   immediately, call `window.invalidate()`, suspend and drop presenter/session/
   device, then drop window before returning from the lifecycle callback.
4. On a new window callback, create a new retained window and presentation
   session. The old drawable's reference is not a guarantee of consumer validity.

## Apple lifecycle

1. Your app must create and attach a CAMetalLayer to its own macOS/iOS view.
   Retain it through unsafe `MetalLayerWindow::retain_app_layer` on the app's
   owner thread; the layer must not be shared with another renderer or have
   properties mutated concurrently.
2. Open the device/session and presenter. Supply actual physical pixel
   dimensions (including backing scale) at layout changes/render callbacks.
   The library configures the layer and validates the acquired drawable extent
   and pixel format. It intentionally does not create a platform UI or infer
   density from another window.
3. On removal, stop rendering, invalidate, suspend and drop the presenter/
   session/device, then drop window lease. New layer means new session.
   Keep framework calls on the owner thread.

## Error policy and limitations

- `Outdated`, `Unavailable`, `Timeout`: skip this frame, retry only when
  a usable app window exists. Configuration is repeated when required.
- `Lost`, `Device(...)`: stop and tear down this presenter. If completion
  cannot be proved, native resources are deliberately quarantined instead of
  freeing potentially active resources. Never reuse that device.
- Support discovery returns the bounded native Vulkan format/mode/alpha
  subset; common preferred SDR configuration is BGRA8/RGBA8, FIFO, opaque
  when available. Metal currently supports BGRA8 linear/sRGB and FIFO.
- Copy requires same device, exact color format/extent, initialized
  single-sample mip, COPY_SOURCE. No arbitrary resize, format conversion,
  HDR/presentation timing, multiple frames-in-flight, X11/Wayland, or real-time
  model viewer in this baseline.
- Validate size/rotation, close/recreate, suspend/resume, format, and native
  queue synchronization on each local platform. A compile-only check is not
  proof that a triangle displayed.

Native reference: Khronos Vulkan WSI and Android NDK ANativeWindow,
Apple CAMetalLayer and MTLCommandBuffer present:
https://docs.vulkan.org/spec/latest/chapters/VK_KHR_surface/wsi.html
https://developer.android.com/ndk/reference/group/a-native-window
https://developer.apple.com/documentation/quartzcore/cametallayer
https://developer.apple.com/documentation/metal/mtlcommandbuffer/present(_:)

Windowed Vulkan startup requires the exact platform instance extensions plus VK_KHR_swapchain before selecting an eligible device. Missing extensions are explicit native errors. The scoped Win32 event pump preserves a host thread's `WM_QUIT`. Metal capability reports require actual drawable timeout support and, on macOS, the display-sync selector.

The current example prefers `supports_direct_render()` and `draw_window_graph`, a complete single-color pass on the acquired image. It uses the matching offscreen copy only when native swapchain usage does not admit color attachment. Direct graph rendering on this new code path still needs local window validation; prior offscreen-copy display is a separate result.

Vulkan successful present returns after queue acceptance, not physical scanout. Rendering remains synchronously completed; acquisition fence is reset/reused only after prior wait, next image commands wait on acquisition, and chain retirement waits for queue completion before destruction. No multiple outstanding application frames.

`cargo run -p lutinrs-gpu --example win32_present -- --indirect` locally exercises two sealed non-indexed indirect packets on the direct drawable (or falls back to ordinary offscreen copy if color attachment usage is unavailable). `draw_window_graph_batch` also accepts ordinary per-span materials and geometry in one direct native pass.

`cargo run -p lutinrs-gpu --example win32_present -- --sequence` locally exercises two compatible color graph pipelines in the same direct native window pass, with the explicit offscreen-copy fallback. Do not combine it with the separate `--indirect` example mode.

`win32_present --indirect --sequence` combines two native material pipelines, each with the sealed typed packet list. The same consumer chooses direct rendering on the acquired drawable or explicitly renders offscreen then copies where required; actual platform validation remains local.
