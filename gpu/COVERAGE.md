# GPU foundational coverage

Status vocabulary: **native probe** = concrete bounded graphics operation;
**contract/metadata** = public safe description, validation or backend
implementation interface; **pending** = general native operation not connected.
A written operation is not a platform-runtime validation result.

| Area | Coverage |
|---|---|
| Vulkan loader/graphics queue | Native probe + persistent instance/device/queue owner and explicit adapter ordinal selection (Android/Windows/Linux; availability varies) |
| Metal default device/queue | Native fixed probe + persistent owner with macOS adapter ordinal and iOS default (system frameworks) |
| Buffer allocation, coherent host map | Native bounded probes, Vulkan & Metal; persistent Metal shared/private and Vulkan coherent mapped/device-local buffers with checked capped reusable staging read/write including batch byte-span upload/readback, and native batch byte-pattern fills |
| Image creation, RGBA clear/readback | Native fixed offscreen probe plus persistent 2D color mip upload/clear/readback, bounded single-submission mip upload/readback and native clear/copy batches, capped reusable private upload/readback staging and direct pitched owned-buffer↔color-mip transfers, Vulkan & Metal |
| Vertex/fragment pipeline, triangle | Native fixed probes both backends; persistent native Vulkan/Metal color/depth graph pipeline + indexed/non-indexed instanced draw, fixed strip primitive restart, validated immutable CPU-owned ordinary indexed/non-indexed native indirect argument packets with reported Vulkan multi-draw/first-instance features, opt-in immutable CPU-proven index range tree avoiding repeated GPU readback and linear full-range validation, per-span vertex/index overrides, portable one-pixel and feature-gated bounded point-list and normalized sprite coordinates; packed integer/normalized/half attributes and typed uniform/texture/sampler bindings |
| Shader graph | Actual bounded vertex/fragment SPIR-V/MSL (1–4 color outputs and native 1–4 attachment passes): arithmetic (floor modulo/trunc remainder), vector construction/swizzle/splat/refraction, scalar/vector math, fragment derivatives, fragment screen position and front-facing flag, alpha cutout, perspective/flat/no-perspective varyings, sampled color/depth (comparison, four-tap equal-weight depth gather or raw scalar), view-relative dimensions at validated constant mip and mip counts and 2D color gradient/bias and bounded constant texel-offset operations, uniforms, mat3/mat4 transforms and bounded mat3/mat4/vec4 palettes with fixed or clamped dynamic indices; bounded vec4 map/zip compute source |
| Texture views, sampling, mip and resolve | Persistent native Vulkan/Metal 2D texture/view/sampler creation (predefined color border on Vulkan/Metal macOS, iOS unsupported) and checked color mip transfer, native region copy and linear mip generation; opt-in exact linear/sRGB RGB8 (Vulkan-only), RGBA8/BGRA8, BC/ETC2/ASTC shaped views (same compression/alpha layout only), feature-gated native sampled single-layer 2D channel swizzle; descriptor/metadata for 1D/2D/3D/array/cube shapes, uncompressed 8/16-bit UNORM/SNORM and float + BC/ETC/EAC/ASTC formats, native Vulkan RGB8/RGB8-sRGB with Metal explicitly unsupported, block-bound copies/views; native ordinary multidimensional uncompressed color allocation/views plus feature-gated Vulkan/Metal BC1 RGBA, BC2, BC3, BC4/5 signed and unsigned, BC6H signed/unsigned HDR, BC7, ETC2 incl. punch-through, EAC signed and unsigned and all 14 ASTC LDR block shapes in 2D/cube formats (opaque BC1 RGB is Vulkan-only; Metal ETC2/ASTC cube-array restriction; both support validated mip-edge partial blocks) and full/partial mip/layer/volume transfers and multi-mip region upload/readback in one staging/submission, distinct image subresource copy including native multi-mip batches and native mip generation; shape-typed 1D/1D-array/2D/3D/cube/cube-array/2D-array sampled graph bindings (checked fixed and bounded dynamic layer; fixed/dynamic bounded texel fetch including depth/volume/array subset), multi-attachment color MSAA resolves implemented |
| Uniform/storage binding & pipeline layouts | Persistent native Metal MSL library and Vulkan SPIR-V module owners; contract and metadata validation; typed vertex/instance index and fragment screen/orientation values, scalar/vector/mat3/mat4 uniforms with exact portable byte packing and aligned bounded shared uniform arena with selective in-place updates and bounded matrix/vector palette source lowering; native graph descriptor-set updates with bounded immutable Vulkan descriptor-set/pool reuse and Metal typed resource slots with aligned uniform subranges connected; arbitrary layouts pending |
| Depth, blend, raster, viewport, scissor | Native Metal and Vulkan independent native depth/stencil clear-only passes (single-submission 1–64 batch), depth-only opaque vertex pass and optional typed alpha-cutout fragment coverage without colors and color+depth attachment/test/write/compare with one-color normalized custom fragment depth, attachment-only stencil operations and independent face masks/references plus blend constant/alpha-to-coverage/raster depth bias, feature-gated wireframe/custom viewport and scissor |
| Command/compute | Persistent synchronous native buffer copy/batch copy with one recycled idle Vulkan command pool/primary buffer/exact completion fence and ordered dependent heterogeneous buffer fills/copies, image clears/copies and pitched buffer↔image transfers in one native submission, color clear/copy batches, bounded graph compute map/zip with reused private count uniform and immutable buffer descriptor sets and separate RGBA8 image map/zip dispatch with retained pipeline and target-owned storage views/immutable descriptors on Vulkan/Metal; record-state and draw/dispatch/copy validation, opaque command traits; generic retained native encoders and arbitrary compute pipelines pending |
| Resource lifetime | Native fixed probe owner order and queue completion; typed generation-scoped resource tables and retirement helper; persistent Metal/Vulkan resource owners; generic submission adapter pending |
| Offscreen targets | Actual fixed 8x8 probes; ordinary persistent graph draw on arbitrary admitted target sizes, Vulkan one-entry target-owned single-color with depth and/or single MSAA resolve framebuffer/view reuse; fixed clear or initialized load policies; same-pipeline multi-span with optional material binding overrides and retained native pass with independently validated geometry/dynamic area, blend and stencil overrides; general encoder pending |
| Window presentation | Native application-owned Win32/Android Vulkan swapchains and Apple CAMetalLayer drawables, actual capability-gated direct single-color graph draw with one framebuffer/view cache per Vulkan swapchain image, or same-device offscreen graph copy/clear/acquire/present/size/loss/retirement, capability negotiation and shared owner-thread consumer; synchronous single-frame baseline, new live-window runtime validation pending; Linux offscreen-first |
| Advanced | Bounded RGBA8 same-coordinate storage-image compute (other storage formats, mip/array image compute and general storage textures pending), general matrix/control flow beyond bounded typed operations, general compute shader lowering, asynchronous transfers and full PBR integration pending |

The independent native probes remain useful for proving the two low-level
backends separately. The general traits must not be presented as a usable
persistent native adapter until resources, submission completion, format
features and presentation are wired through the appropriate backend.

Metal and Vulkan graph multisample color resolve implemented, with native format/sample support queries and validated resolve destination.

## Scene integration coordinate checkpoint (not integrated)

Future #185 must normalize the GL-default scene camera clip coordinates to the
GPU graph convention using `(x,-y,(z+w)/2,w)`, or `(x,-y,z,w)` for an already
ZeroToOne depth camera. The GPU graph uses a Vulkan positive-height viewport,
0..1 depth, and its Metal lowering already flips Y; no additional Metal-specific
scene conversion. Depth clear/comparison, winding/culling, picking, and image
row/readback orientation require local integration validation. This branch does
not access or modify #182/#185 and supplies only the contract.

- Win32 stage 2 (source): native surface capabilities, exact-format swapchain, bounded acquisition/fence, full-color clear, queue present, resize/discard retirement and uncertain-completion quarantine. Synchronous single-frame baseline; rendered-texture copy and actual local Windows validation pending. Android/Apple presentation still pending.

- Win32 stage 3 (source): complete owned offscreen render target to acquired image copy (same context/format/extent, initialized mip and COPY_SOURCE). No scaling, conversion or foreign resources. Local GPU validation pending.

- Android WSI (source): caller's app-owned ANativeWindow lease/acquire/release/invalidate, native Android Vulkan surface, shared swapchain clear/rendered-texture copy/acquire/present/resize. Requires local Android app lifecycle integration and actual device validation; no surface discovery.

- Apple WSI (source): app-supplied validated retained CAMetalLayer; exclusive lease, real drawable configuration/acquisition/clear/same-device rendered texture blit/native presentation, resize by explicit pixel dimensions and layer invalidation. macOS/iOS compile and live display pending; BGRA8 FIFO baseline only.

- Shared WSI negotiation: exact enumerated Vulkan subset, native currentExtent or bounded variable extent, actual per-chain observed client size and resize detection; Apple fixed supported BGRA8 FIFO subset with caller-supplied pixel dimensions. Explicit suspend releases current chain/drawable. No hidden format conversion or platform fallback.
