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

An exact app-owned R10G10B10A2 buffer can use
`NativeVulkanImageDevice::bind_rgba10_buffer`. The bridge checks the
concrete `VK_FORMAT_A2B10G10R10_UNORM_PACK32` equivalent in both the
physical-device external-image query and the Android buffer properties.
It retains dedicated Vulkan memory/image and buffer ownership; it
does not reinterpret RGBA8, transfer queue ownership, sample pixels or
claim HDR. A device may reject allocation or packed import independently.
See [Khronos Android hardware-buffer equivalence and import rules](https://registry.khronos.org/vulkan/specs/latest/pdf/vkspec.pdf#page=1261)
and the [Android NDK buffer-format mapping](https://android.googlesource.com/platform/frameworks/native/+/17a9c62a2e14faabcd54387241c0c1b3e4896441/libs/nativewindow/include/android/hardware_buffer.h).

`bind_f16_buffer` uses the same dedicated-memory lifecycle with the
distinct concrete `VK_FORMAT_R16G16B16A16_SFLOAT` equivalent for an
app-owned RGBA_F16 allocation. It never infers eligibility from packed
10-bit or RGBA8 support; driver usage/properties must match. Vulkan
binding alone does not authorize sampling, queue transfer, or HDR
presentation. See [the Khronos AHB equivalence table](https://registry.khronos.org/vulkan/specs/latest/pdf/vkspec.pdf#page=1261)
and [the Android native format declaration](https://android.googlesource.com/platform/frameworks/native/+/17a9c62a2e14faabcd54387241c0c1b3e4896441/libs/nativewindow/include/android/hardware_buffer.h).

The device remains the native owner of its imported image and dedicated
memory even if an application forgets the Rust guard. It refuses another
bind while recording an outstanding child; explicit reclamation or device
drop destroys the image before freeing its memory and destroying the
device. This applies only to this binding-only API: no queue command can
refer to these unexposed handles. See the
[Khronos device-child teardown rule](https://registry.khronos.org/VulkanSC/specs/1.0-extensions/man/html/vkDestroyDevice.html).

The emulator fixture also decodes a deterministic PNG directly into a
CPU-writable, GPU-sampleable F16 hardware allocation and passes that same
allocation to Vulkan after synchronous CPU readback and unlock. This checks
the resource handoff up to binding, not GPU sampling or the preservation of
pixels across an external queue ownership/layout transition. Unsupported
shared allocation or import is reported separately.

### Coherent private readback on the Vulkan queue

The private queue can allocate a bounded coherent host-visible buffer and
record a real Vulkan fill, followed by a transfer-write to host-read
barrier. A successful queue fence wait is required before borrowing a
read-only view of the mapped words. Pending, timed-out, and failed commands
do not expose bytes, and the private allocation cannot be replaced while
the queue is pending. The fixture submits two asymmetric fill patterns
into the same allocation. It does not import Android images or assert GPU
execution speed.

The host dependency follows [Vulkan synchronization examples](https://docs.vulkan.org/guide/latest/synchronization_examples.html)
and the [vkCmdFillBuffer](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdFillBuffer.html)
transfer access requirements.

The private queue also supports an RGBA8 image clear followed by an
image-to-host-buffer copy. Prior pixel values are discarded intentionally
for this fully overwritten private image. The transfer-write to transfer-read
image barrier and transfer-write to host-read memory barrier have distinct
roles. The app borrows tightly packed RGBA bytes after a successful fence
wait; the fixture uses a non-square 7×3 image and two distinct colors.
This is not yet a copy from an Android hardware image and does not represent
external queue ownership or an HDR path. See [Vulkan clear commands](https://docs.vulkan.org/spec/latest/chapters/clears.html)
and [image-to-buffer transfer](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdCopyImageToBuffer.html).

Before a prospective Android-to-Vulkan transfer, the application can ask
whether the exact F16 hardware allocation is eligible as a sampled image
with transfer-source usage. The query checks the concrete format, size,
dedicated Android external-memory support and the driver's required Android
usage flags against that allocation. This is not a queue acquisition,
transfer operation, or evidence that previously written pixels survive a
layout transition. See the
[Android hardware buffer usage and import rules](https://docs.vulkan.org/spec/latest/chapters/memory.html#memory-external-android-hardware-buffer).

The queue's private recorder now settles its fence before the resource
owner destroys the command pool, readback allocation, image or logical
device. This separates command recording from ownership of image and
staging resources without exporting raw command handles. It also gives a
later Android external-image queue the same error and timeout discipline
instead of rebuilding a second fence lifecycle.

### Controlled F16 decoder-to-Vulkan transfer

This separate, bounded producer owns both the app's Android allocation and
its dedicated Vulkan image. It discards undefined contents only once, before
the first producer write, establishes GENERAL and releases to the foreign
queue family. A confirmed fence permits synchronous Android CPU decode and
unlock. A subsequent Vulkan acquisition uses GENERAL as its old layout,
copies exact F16 image data to the device's coherent staging allocation,
and returns the source to Android before exposing a borrowed result. A
pending copy or uncertain failure cannot grant CPU/write or result access.
The fixture uses two distinct synthetic PNG16 patterns in succession and
compares both to independent CPU decoding. This is not a test of arbitrary
foreign buffers, display/HDR presentation, or rendering performance.

A mismatched decoder extent is rejected before native CPU locking, so it
cannot change ownership or invalidate a completed view. The row API exposes
only active packed pixels and returns no view before completion.

Fence-gated readback can copy a checked rectangle instead of every F16
pixel. The whole image still follows Android/Vulkan ownership transitions,
but the GPU copies only the requested texels into a tight prefix. A
region-relative row view never forms a Rust slice over an unwritten or stale
tail. This path uses the same private graphics queue; [Vulkan's transfer
granularity](https://docs.vulkan.org/refpages/latest/refpages/source/VkQueueFamilyProperties.html)
allows pixel-aligned copies on graphics-capable queue families.
