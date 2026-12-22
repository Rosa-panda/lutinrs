# Direct Vulkan queue ownership foundation

The Rust Vulkan 1.0 module links the public NDK loader and owns an
application-private instance, bounds physical-device/queue-family
enumeration, selects an available graphics family, and owns one logical
device, queue, command pool, reusable command buffer and fence. It does not
enumerate stable device IDs, import foreign GPU handles, capture a screen,
load externally supplied shaders or open a swapchain.

The initial executable seam records an empty one-time command buffer and
submits it to the real app graphics queue. A finite caller-controlled
fence wait distinguishes idle, pending/timeout and completion. A pending
command cannot be reset/resubmitted. Normal callers drain it explicitly;
destruction waits for outstanding work only as a safety fallback. If a
driver cannot establish even device-idle completion, the exceptional
cleanup path deliberately avoids destroying possibly in-use resources and
their parent instance. Device-lost status is handled separately.

References: [Android NDK stable Vulkan API](https://developer.android.com/ndk/guides/stable_apis#vulkan),
[Android Vulkan queue example](https://developer.android.com/codelabs/beginning-vulkan-on-android),
and [Vulkan specification](https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html)
(queue submission, command/fence lifetime and device loss).
Four NDK ABIs check structure mirrors, constants, pointer/non-dispatchable
handle width and official declarations. ARM32's Vulkan hardfloat PCS does
not affect these pointer/integer-only entry points; no by-value float
function is exported here. The emulator fixture performs two real empty
submissions with completion and reuse, or records driver unavailability.
No GPU throughput or hardware-buffer Vulkan import result is claimed.
