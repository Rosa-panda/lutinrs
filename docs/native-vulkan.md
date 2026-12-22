# Direct Vulkan queue ownership foundation

The Rust Vulkan 1.0 queue module links the public NDK loader and owns an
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
No GPU throughput result is claimed.

## Optional concrete AHardwareBuffer import

A separate private Vulkan 1.1 device enables exactly the public Android AHB
external-memory and foreign queue-family extensions. It checks physical API
version, device extension names and external concrete RGBA image import
properties, including the buffer usage requested by the driver. Actual AHB
allocation size and memoryTypeBits supply a dedicated image memory import.
The specification forbids querying ordinary image memory requirements
before an AHB image is bound, so the module does not make that call.

The bound-image guard borrows the app-owned sampled buffer and private
device, destroys the image before freeing its memory, and never submits a
GPU read or layout/ownership transition. There is no foreign image import,
generic raw Vulkan dispatch or screen access. This is a binding-only
extension seam; a later module must implement explicit synchronization and
foreign queue ownership transitions before actual GPU use.

References: [Khronos AHB extension](https://docs.vulkan.org/refpages/latest/refpages/source/VK_ANDROID_external_memory_android_hardware_buffer.html),
[Khronos memory allocation rules](https://docs.vulkan.org/spec/latest/chapters/memory.html),
and [public external image capability queries](https://docs.vulkan.org/spec/latest/chapters/capabilities.html).
The API 35 emulator uses a synthetic private RGBA allocation with CPU
unlock complete and verifies real dedicated bind/teardown if supported;
unsupported driver/format/usage cases are explicitly reported. No claim of
Vulkan rendering or reading imported memory.
