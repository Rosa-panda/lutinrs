# lutinrs-gpu

A separate, zero-dependency Rust crate for native graphics, independent of
the Android bridge and the scene/modeling crate. Public descriptors use
ordinary Rust values instead of Vulkan handles or Objective-C pointers.

Start at [API.md](API.md) for the crate-local dependency/import, native platform mapping, public API entry points and ordinary consumer examples; [COVERAGE.md](COVERAGE.md) distinguishes implementation from contract. Global repository cargo API indexing is a separate local integration task.

## Current handoff

`native_device::NativeDevice` is the implemented synchronous safe facade over the native Vulkan/Metal paths. It uses persistent device-owned resources, CPU-visible buffers, 2D texture uploads/readbacks/copies/mip generation, sampled texture/sampler/uniform graph bindings, depth testing, MSAA resolve, indexed/instanced draw, custom viewport/scissor and bounded vec4 compute dispatch. See [COVERAGE.md](COVERAGE.md) for implementation versus contract status. The generic Device/Encoder and Surface interfaces are still separate contracts; full native presentation, retained multi-draw encoders and async submissions are not complete.

Local acceptance entry points (each requires an available native graphics device for its backend):

```sh
cargo run -p lutinrs-gpu --example persistent_resources
cargo run -p lutinrs-gpu --example graph_render
cargo run -p lutinrs-gpu --example textured_graph
cargo run -p lutinrs-gpu --example depth_graph
cargo run -p lutinrs-gpu --example batch_graph
cargo run -p lutinrs-gpu --example shaped_images
cargo run -p lutinrs-gpu --example spatial_graph
cargo run -p lutinrs-gpu --example msaa_graph
cargo run -p lutinrs-gpu --example mip_chain
```

These examples are ordinary synthetic consumer programs, not claims of a completed runtime acceptance on every operating system. The fixed offscreen probes have separate CI receipts; a local maintainer should validate actual generic render examples and native validation-layer messages before release. See following milestone notes for API detail.

## First milestone (historical fixed probes)

- Validated 2D textures, buffers, mip levels, logical byte sizes, copy
  directions, ranges and linear row layouts. Device limits and actual
  allocation size are deliberately not inferred from these descriptions.
- Fixed native Vulkan loader version query: Linux, Android, Windows.
  The loader handle is private and released after the query. Loader version
  is not hardware support or a successful device creation.
- Transient Vulkan 1.0 core logical-device/graphics-queue creation and
  destruction. No GPU commands are submitted and no handles escape the probe.
- Vulkan 1.1 is the proposed baseline, not a claim about installed devices.
- Bounded native transfer-buffer allocation, coherent host mapping, byte
  copy/compare and ordered destruction. Nothing is submitted to the GPU;
  this validates mapped storage, not GPU readback or computation.
- Fixed native 8×8 RGBA8 clear to opaque magenta, image-to-buffer transfer,
  transfer-to-host synchronization and exact pixel verification. This is an
  offscreen transfer probe. The triangle acceptance uses a native vertex
  buffer, SPIR-V shaders, color attachment, render pass, graphics pipeline
  and exact pixel-center validation (18 green/46 black pixels).
- Apple Metal uses system-framework device and command queue, shared buffer,
  private RGBA8 render target, a render-pass clear or MSL triangle pipeline,
  blit to padded shared storage and completion-checked packed readback.
  Native availability is still platform-dependent. The fixed probes predate the persistent APIs described above.

Try the public API:

```sh
cargo run -p lutinrs-gpu --example offscreen_plan
cargo test -p lutinrs-gpu --locked
```

The example checks a 640×360 RGBA offscreen/readback plan and probes the
native loader and creates/destroys a transient graphics device. It also
checks 4096 synthetic bytes through native mapped buffer storage, then submits
one actual native offscreen image clear/transfer and then draws a triangle;
both compare all 256 bytes against expected pixel values. Set LUTINRS_GPU_REQUIRE_VULKAN=1 on a Vulkan host to treat loader
absence as an error; LUTINRS_GPU_REQUIRE_DEVICE=1 requires actual device
creation, coherent buffer mapping and offscreen readback. Linux CI selects
lavapipe when its ICD is present; the fixed Khronos validation layer is
required when installed.

## Original layer plan

1. Persistent native device/queue lifetime; bounded buffer/texture resource creation,
   memory requirements, command submission and offscreen readback.
2. Typed visual shader expression subset, lowering to SPIR-V and MSL.
3. Render pipelines, triangle draw and independently checked image output.
4. Window surfaces and swapchain lifecycle, after offscreen validation.
5. Expand and validate Metal beyond the fixed probes on supported Apple hardware.

Resource retirement: the clear probe uses one temporary queue. It establishes
queue completion before mapping or destroying the resources. If queue and
device waits both fail without confirming completion or device loss, it
quarantines the possibly in-use buffer, image, command pool, device, instance
and loader rather than freeing them. Further offscreen probes are disabled
for that process. This bounded failure-path leak is intentional.

Each step must have a real consumer and report which native checks ran.
Unsupported backends stay explicit. Do not infer GPU output from host
descriptor unit tests or compile-only cross-target checks.

## ABI and specifications

- [Khronos Vulkan specification](https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html):
  global instance commands, device and queue lifetime, and loader version queries; missing enumeration
  denotes a Vulkan 1.0 loader.
- [Android native Vulkan support](https://developer.android.com/games/develop/vulkan/native-engine-support):
  device baseline/profile requirements are separate from the loader.
- [Windows LoadLibraryExW](https://learn.microsoft.com/en-us/windows/win32/api/libloaderapi/nf-libloaderapi-loadlibraryexw):
  load the fixed Vulkan DLL from the system directory.
- [Apple Metal default GPU](https://developer.apple.com/documentation/metal/getting-the-default-gpu):
  system device availability; link CoreGraphics on macOS, no Apple physical-device claim.

- [Vulkan memory type flags](https://docs.vulkan.org/refpages/latest/refpages/source/VkMemoryPropertyFlagBits.html)
  and [vkMapMemory](https://docs.vulkan.org/refpages/latest/refpages/source/vkMapMemory.html):
  the mapped probe requires host visibility and coherence, and submits no GPU work.

- [Vulkan synchronization examples](https://docs.vulkan.org/guide/latest/synchronization_examples.html)
  and [vkQueueWaitIdle](https://docs.vulkan.org/refpages/latest/refpages/source/vkQueueWaitIdle.html):
  layout transitions and transfer-to-host visibility are explicit; queue completion
  precedes any CPU read or normal resource retirement.

- [Vulkan lost-device rules](https://docs.vulkan.org/spec/latest/chapters/devsandqueues.html#devsandqueues-lost-device): device-lost status establishes retirement eligibility for pending resources, but not valid image contents.

Fixed SPIR-V shader words are emitted directly from the SPIR-V 1.0 grammar;
`cargo run -p lutinrs-gpu --example shader_fixture` writes the two test modules
under target/lutinrs-gpu-shaders for the independent spirv-val check.

Apple references: [render pass setup](https://developer.apple.com/documentation/Metal/customizing-render-pass-setup), [reading pixel data through a blit](https://developer.apple.com/documentation/metal/reading-pixel-data-from-a-drawable-texture). Metal has no Vulkan-style loader version or queue-family number; these common receipt fields are optional. Fixed MSL source is original and intentionally matches the Vulkan geometry with a y-coordinate convention adjustment.

## General backend API contracts

The `api` module exposes validated sampler, view, shader source, vertex,
bind group, color/depth, blend, raster, render pass and surface descriptors;
opaque device/command/submission traits describe buffers, texture read/write,
instanced/indexed drawing, compute, presentation and resource retirement.
These are the public implementation contracts, not fake working native
adapters. Fixed offscreen probes have concrete native implementations;
persistent general device/encoder and platform-window adapters remain to fill.

## Typed visual shader graph

`shader::Graph` provides bounded SSA scalar/vector expressions with Rust type
markers, unique input locations, finite constants and cross-graph checks. The
same graph lowers to complete SPIR-V 1.0 and Metal vertex/fragment modules; it emits
shared nodes once, rather than repeatedly expanding an expression tree.
Arithmetic, dot/cross/normalize/reflect, clamp/mix/pow, vector scaling and
components are supported. Vertex position and typed interpolated varyings can be linked to fragment
inputs before native pipeline creation. Color texture2D and sampler bindings lower to separate Vulkan set-zero
resources and matching Metal indices; implicit fragment sampling and explicit
LOD sampling are implemented. Depth texture comparison sampling is available in fragment graphs; scalar/vector
uniform blocks and a column-major mat4 transform lower to standard Vulkan
uniform layouts and Metal constant-buffer arguments. Metal reserves vertex
stream buffer indices 0..7 and maps shader uniforms to binding+8. Bounded compute element maps are implemented; general matrix expressions, storage shader bindings and control flow remain pending.

The `command_state` module supplies reusable render/compute/copy encoder
state transitions, checked buffer-copy ranges and monotonic retirement
bookkeeping. It never assumes submission completion: a backend must use
native synchronization to advance completion, and retain pending owners on
ambiguous driver waits. `api::SurfaceProvider` expects an owned platform
window lease, not an unrestricted raw pointer. Native platform window
adapters remain a separate implementation step.

`resource` adds typed, generational and table-scoped keys for buffer, texture,
view, sampler, shader, binding layout/group, render/compute pipeline, depth
and surface owners. The table rejects stale/cross-device identities and returns
removed owners for native completion-based retirement. An undrained retirement
queue intentionally retains its owners rather than destroying potentially in-use
resources. The concrete generic device implementations must manage both.

Backend-independent bind-group and render-target metadata validators check
binding type, ranges/alignment, sampled view/sampler compatibility, attachment
format, extent, mip, sample count and resolve compatibility. Native resource
ownership, descriptor updates, depth/resolve execution and format capabilities
still require the general Vulkan/Metal device adapter.

The broader `image` module provides validated 1D/2D/3D/array/cube shapes,
common scalar/vector/color/depth/stencil and BC/ETC2/EAC/ASTC format vocabulary,
logical block/mip sizes, scoped views, block-aligned subresource regions and
linear row/slice transfer ranges. The `ImageDevice` / `ImageEncoder` extension
contracts expose generic uploads/readback/copies/mip generation; native format
feature discovery and execution remain pending.

The typed graph also provides a bounded 1D compute element map, emitting
SPIR-V and MSL for an owned vec4 storage-buffer source/destination pair and a
count uniform. Vulkan checks invocation index against count and actual runtime
array lengths; the Metal adapter must apply the provided descriptor-range
validation before dispatch, and the generated kernel guards the count. The bounded native map dispatch is connected; arbitrary compute pipeline execution remains pending.

`native_device::NativeDevice` now provides concrete persistent Metal device/queue
and opaque owners for zero-initialized shared buffers, checked read/write,
private 2D textures, scoped views, sampler states and MSL libraries. Resource
owners retain their creating device; cross-device use is rejected. Initial
owners are thread-local and clone through internal Rc, never through raw
Objective-C pointers. The corresponding persistent Vulkan resources are described next; general native encoders and presentation remain pending.

Persistent Vulkan device/instance/queue now shares the same fixed loader and
native initialization as the probes. Coherent host-visible buffer owners
keep the mapping for their lifetime, initialize its bytes once, verify device
identity and range on each access, and unmap/destroy/free before releasing the
parent device/instance/loader. Persistent Vulkan 2D image/view/sampler/SPIR-V module owners now share the
same context and checked allocation lifetime. Vulkan optional anisotropy is
rejected until feature negotiation enables it. General retained encoders, asynchronous submission and presentation remain pending.

The `persistent_resources` public example exercises reusable resource owners
rather than the temporary fixed probes. Run it locally on an available native
backend; it creates a buffer, checks a small CPU write/read, and creates a
texture view, sampler and shader owner. It does not submit GPU work or imply
full native rendering support.

The concrete persistent device also supports a synchronous native buffer
copy, with checked non-overlapping ranges and 4-byte alignment. Vulkan records
copy/barriers and waits before releasing its command pool; Metal records and
waits for an actual blit command. Host-visible readback only occurs after the
normal completion path; ambiguous native wait results quarantine the involved
owners and reject further work on that context. Asynchronous/general encoders
remain outside this stage.

Persistent 2D color textures now support synchronous full-mip upload, clear
and tightly packed readback through native staging copies/render clear. Vulkan
tracks each mip layout and rejects unknown/uninitialized reads; Metal tracks
initialized mips and uses padded-row shared blit buffers. The same completion
quarantine protects staging and texture owners. These concrete transfer operations do not yet include depth/stencil copies.

The graph-generated bounded compute map now has concrete synchronous native
execution: Vulkan uses a matching storage/uniform descriptor set and compute
pipeline, Metal compiles the graph MSL and dispatches a native compute encoder.
The shader source fields are private, dispatch/buffer counts are checked, and
native completion precedes mapped readback. This is a specialized ordinary
vec4 element map, not arbitrary unvalidated shader execution or a general
asynchronous compute adapter.

The `render_plan` module validates immutable graph-generated vertex/fragment
interfaces, native vertex attribute formats and ranges, draw/index/instance
ranges, and color attachment compatibility. The persistent Metal adapter now
creates real reusable color-only pipelines from these graphs, issues synchronous
indexed/non-indexed instanced draws to owned texture mips, and keeps resources
through command completion. Actual index bytes are scanned in bounded scratch
before non-robust draw submission (index buffer requires copy-source usage).
The corresponding Vulkan graph pipeline and later binding/depth extensions are described next.

The corresponding persistent Vulkan graph pipeline reuses the fixed probe's
native render-pass, shader, image-view/framebuffer and graphics pipeline ABI.
Dynamic viewport/scissor permit varying target extents; indexed and instanced
draws use the same CPU-side bounds validation as Metal. Tracked image layouts
include color attachments and transition to transfer readback after drawing.
This color-only graph path currently rejects external shader bindings, depth,
multisample attachments and point-list point-size output; those are not claimed.

Initial graph rendering limits remain conservative: at most 8 vertex buffers,
16 attribute/varying locations, 2048-byte stride, and 4096×4096 viewport.
Vulkan queries actual color-attachment/blend and vertex format support before
building pipelines; point-list rendering requires the explicit one-pixel vertex point-size path.

For local acceptance, `cargo run -p lutinrs-gpu --example graph_render`
creates typed vertex/fragment graphs, native persistent vertex/index buffers and
an 8×8 target, submits an indexed instanced draw, and checks packed readback.
The example is a consumer, not a claim that it was run on each platform.

Graph pipelines merge immutable shader binding metadata across vertex/fragment
stages. The initial typed bind path validates resource type, initialized mip
range, comparison sampler, uniform byte range and device identity, and rejects
texture feedback from the active render target. Metal now binds actual uniform
buffers, sampled texture views and samplers to their stage-specific indices.
The matching Vulkan descriptor-set wiring follows below. Depth sampling requires an initialized depth target.

The matching Vulkan graph binding path now creates a descriptor-set layout,
pool/set and native descriptor writes from the merged typed shader interface.
Sampled mip transitions are deduplicated and checked initialized, and image
layouts are tracked through shader-read and later transfer/attachment use.
Color/texture format filtering support is checked conservatively. Binding
owners and descriptor pools remain live until synchronous completion; arbitrary
binding arrays/sets, dynamic offsets and native storage bindings remain pending.

The `textured_graph` example connects matrix and tint uniforms, a sampled
2D texture and sampler to both native backends and reads a color target back.
It is provided for local acceptance, not executed as part of authoring.

Graph render descriptors now accept one matching depth attachment with a checked
clear value, format, mip and extent. Metal creates a real depth-stencil state
(compare/write), binds the depth target and marks initialized depth mips after
completion. Sampling from the active depth target is rejected as feedback.
The corresponding Vulkan native depth attachment and later MSAA resolve extensions follow below. The attachment-only stencil baseline is now described below.

Both persistent native backends implement optional depth attachment clear/test/write/compare for graph color rendering. Depth-only passes now use the dedicated vertex-only graph pipeline; multisample resolve is described below. Native execution of this stage is not validated here.

Multisample graph descriptors specify `samples` (1/2/4/8). Metal and Vulkan resolve into a separately supplied `DrawRequest.resolve` single-sample color target. Native format/sample support is required. MSAA attachments are not directly readable.

Graph pipelines may preserve prior initialized color and/or depth contents for sequential compositing. The clear values are ignored for preserved attachments; uninitialized loads are rejected, and multisample color preservation is not offered because color samples are discarded on resolve. This is not yet a retained multi-draw encoder.

Each graph draw may set a checked target-bounded viewport (including depth range) and scissor; omitted values cover the full target. Both native backends bind these dynamically.

`NativeDevice::generate_mips` generates all admitted color mip levels from level zero using native Metal blit generation or Vulkan per-level linear blits. It requires initialized base content and sampled/transfer usage. Exact native filtering and rounding are backend-specific; initialized levels are tracked only after completion.

`copy_texture` accepts two validated `ColorRegion` rectangles on distinct native 2D color textures with identical formats and matching copy usage. Partial destinations must already be initialized, preventing exposure of unwritten texels; a full destination write initializes its mip after native completion.

The typed shader graph adds vector construction, length/refraction, unary math (abs/sign/floor/ceil/fract/sin/cos/exp2/log2/sqrt/inverse_sqrt) and min/max/step/smoothstep in the graphics and bounded compute lowering paths. These map to GLSL.std.450 and Metal standard-library operations; caller handles math domain restrictions and cross-backend rounding.

`NativeDevice::open_adapter` permits bounded ordinary native graphics adapter ordinal selection (Vulkan physical enumerations; macOS Metal device array; iOS default at ordinal zero). Ordinal order is not a persistent hardware identifier. Missing adapters return explicit errors; default open remains unchanged.

`SurfaceSession<S>` is a safe reusable lifecycle wrapper for a platform-supplied `Surface`: configuration generations, suspend/outdated/lost state, single outstanding frame lease and automatic discard on drop. Native Win32/Android/Metal window presentation still needs its concrete platform adapter; this helper does not create or access windows.

`NativeDevice::create_image` / `create_image_view` now allocate ordinary 1D/2D/3D, array and cube color resources on both native backends, with owned views. This is a sampled/transfer baseline; compressed 2D/cube textures are Vulkan feature-gated, and Metal BC/ETC2/EAC/ASTC LDR support is device-gated, and storage/attachment and multisample shaped images are rejected. Vulkan cube-array views are enabled only if the selected adapter reports imageCubeArray; unsupported adapters return an explicit error; Metal native 3D/cube subset views use documented texture-view casts; 1D-array subset views and 1D mip chains remain explicit pending. Complete shaped subresource transfers are now implemented; graph binding remains separate. Metal one-mip 1D blit uses documented height/depth-one regions.

`upload_image` / `read_image` operate on a complete mip and one layer or cube face, or the full depth of a 3D mip. Native staging uses checked packed input and per-subresource layout/initialization state; Metal privately pads rows/slices. The `shaped_images` example roundtrips synthetic bytes. 3D/cube shaped resources now have typed sampled graph bindings; 2D array sampled graph bindings with fixed checked layer now covered.

`generate_image_mips` uses native linear blit chains for shaped Vulkan images and native Metal mip generation. Every base layer/face must be initialized; 3D uses full volume dimensions. Metal 32-bit-float filtering is deliberately not claimed. Mip state is advanced only on completion.

`Graph::texture3d`, `texture_cube`, and `sample_spatial_lod` produce typed 3D/cube sampled images in SPIR-V/MSL. `GraphBindingResource::ShapedTexture` requires the exact view dimension and initialized mip/layer range. Both persistent native layers bind these resources, retaining owners through completion. The local `spatial_graph` example combines volume and cube samples without a scene/renderer dependency.

`texture2d_array` / `sample_array_lod` lower typed fixed-layer array sampling to Metal and SPIR-V. The graph tracks minimum layer count (maximum fixed index + 1) across stages; the native binding validates the actual initialized view range. Cube-array fixed-index graph sampling has its separate typed direction and checked six-layer minimum; bounded dynamic fixed-view-count 2D-array and cube-array indices are implemented; all declared view layers must be initialized, and non-finite indices select zero.

`draw_graph_batch` submits a bounded set of ordinary indexed/nonindexed/instance spans in one native pass using one pipeline, shared attachments, shared bound resources and draw area. All span and index bounds are checked before recording; target clear/load/resolve, descriptor binding and queue completion happen once. Heterogeneous pipelines/bind groups and fully asynchronous encoders remain pending.

`BufferPlacement::DeviceLocal` admits aligned, transfer-destination buffer storage: actual private Metal or device-local unmapped Vulkan allocation, initialized by native fill. Explicit staging copy handles writes and reads (readback aligns only the copied interval and exposes the requested bytes). It works with existing graph/compute resource bindings. Host-visible buffers remain the default; no GPU-only memory is mapped directly.

`GraphDepthDescriptor` and `draw_depth_graph` implement an ordinary single-sample vertex-only pass with no color image or fragment shader on either native backend. Depth sample targets can subsequently use typed depth comparison sampling. `depth_only` example demonstrates this sequence; actual runtime acceptance remains local.

Graph depth attachments also accept finite optional `DepthBias { constant, slope }`: Vulkan raster depth-bias state and Metal encoder depth bias, with zero clamp (optional Vulkan clamp feature is not enabled). Exact native bias units/rounding are implementation-dependent.

Typed fragment graphs additionally expose `derivative_x`, `derivative_y`, and `fwidth` using core SPIR-V 207–209 / Metal derivative builtins. Vertex and compute graphs explicitly reject derivative nodes; no optional derivative-control capability is claimed.

Typed vector operations now include checked channel swizzles, scalar splats, four-scalar vector construction and arithmetic negation in both graphics/compute SPIR-V and MSL lowering. These are ordinary graph nodes, not string-injected shaders.

Normal-matrix support uses typed `uniform_mat3` / `transform3`: column-major three vec3 columns padded to 16-byte stride (48 bytes). Both native uniform binding paths validate that range; SPIR-V matrix stride/column-major and Metal float3x3 lower explicitly.

Ordinary stencil masking supports a single-sample attachment-only `Depth32FloatStencil8` format (native support required), per-face compare/fail/depth-fail/pass ops, 8-bit masks/reference and clear, and depth+stencil preservation between passes. Native Metal depth-stencil state and Vulkan front/back stencil states are connected; combined-format texture sampling, direct copies and multisample stencil remain explicitly unsupported. `stencil_graph` writes a triangle mask then tests it during a fullscreen color draw.

`GraphBindingResource::UniformAt { buffer, offset }` binds a fixed 256-byte-aligned uniform subrange, validated against the graph scalar/vector/matrix byte range. Native Vulkan descriptor offset and Metal buffer offset are populated directly; no dynamic descriptor feature is used. Existing `Uniform` remains offset zero.

`Graph::fragment_pair` emits two typed color outputs (SPIR-V location 0/1 and MSL color(0)/color(1)); native graph pipelines accept a matching second color target for the pair.

The native two-color attachment baseline uses `fragment_pair`, `GraphRenderDescriptor.second_color` and `DrawRequest.second_color`. Both color textures are distinct with matching extents and sample counts; multisample draws require separate matching single-sample resolve destinations via `DrawRequest.resolve` and `ColorTarget.resolve`; Independent blend/write-mask is supported by Metal and Vulkan adapters reporting independentBlend; otherwise matching attachment state is required. Each has an independent clear color/format, and preservation applies to both. Additional contiguous color locations 2 and 3 use `GraphRenderDescriptor.additional_colors` and `DrawRequest.additional_colors`; each multisampled attachment has its own matching resolve. `dual_color` reads both attachments independently.

Graph fixed-function blending includes constant color/alpha factors and finite normalized blend constants (Vulkan pipeline blend constants / Metal encoder blend color). Optional alpha-to-coverage is enabled only for multisampled color pipelines; single-sample requests are rejected.

`Graph::vertex_points` emits a fixed 1.0 point-size builtin on SPIR-V and Metal. PointList pipelines require this typed stage; wide point size is deliberately not claimed without optional native features. Line/triangle interfaces remain unchanged.

`Graph::fragment_cutout` adds typed scalar-threshold alpha discard, using SPIR-V structured selection/kill and Metal discard_fragment. This is a normal single-color fragment stage, not arbitrary branch injection; derivative nodes are computed before the discard.

`copy_image` directly copies a full matching shaped mip/layer or volume between distinct native images with initialized source, matching format/extent/type and transfer usage. Device-local contents never roundtrip through CPU. Metal one-mip 1D copies use ordinary documented single-row regions. `shaped_images` now exercises this before packed readback.

`copy_buffer_batch` uses one Vulkan native copy-region array or one Metal blit encoder and one submission for many aligned regions between distinct buffers. The destination intervals are checked for overlap; source read ranges may overlap. Both host-visible and device-local storage are supported.

`upload_image_region` / `read_image_region` support a validated tightly packed rectangle or 3D box in one array layer or cube face. Partial writes require already initialized mip/layer contents; partial reads require initialized source. Native Vulkan regions and Metal padded staging handle the actual offset and extent. Full subresource transfer methods delegate to the same path.

The renderable 2D texture path also supports checked packed `upload_texture_region` / `read_texture_region` rectangles, preserving initialized texels outside a partial write. Existing full mip calls delegate to this path; `persistent_resources` includes a one-pixel regional roundtrip.

Metal shaped image views now implement documented 3D mip-range and cube/cube-array face/mip subviews using exact slice ranges (six faces per cube). The portable view validation is still enforced, and unsupported 1D-array subview casts remain explicit.

Metal's blit documentation explicitly supports one-dimensional regions of height/depth 1 and requires zero inter-image stride for 2D transfers. The single-mip 1D shaped upload/read/copy path is now admitted; non-3D transfers set native bytesPerImage to zero while still retaining their checked private staging allocation. Metal 1D mip chains remain pending.

The single-mip 1D shaped texture can also be consumed by `texture1d` / `sample_line`, with a typed scalar fragment coordinate, explicit Vulkan Sampled1D capability and Metal texture1d. No 1D-array sampling or multi-mip Metal line texture is claimed. `spatial_graph` now includes this resource type.

Single-mip 1D arrays can now be declared with `texture1d_array` and sampled using `sample_line_array` or `sample_line_array_dynamic` (fixed or bounded dynamic layer; fragment stage). Native view bindings validate the shape, initialized layer range and one mip. Metal identity/full view only; subset views remain pending.

Run the two-target consumer example with `--msaa` to exercise paired resolves on a supported adapter; the default still exercises the single-sample pass. This new path has not been device-validated in the cloud.

The typed graph also supports scalar comparisons and value selection through `Graph::select`; generated SPIR-V 1.0 explicitly splats a scalar boolean when selecting vectors. Both alternatives are evaluated before selection.

Fixed ordinary 2D color texel reads (`Graph::fetch_texel2d`) lower to Vulkan `OpImageFetch` and Metal texture `read`; the view dimensions/mips are validated from the graph, with no implicit sampler or external texture access.

The bounded element-compute graph can now zip two owned vec4 streams and write a distinct output. Both native backends bind the second stream; Vulkan guards its runtime array length, and Metal uses validated ranges and the guarded invocation count. `persistent_resources --zip` is a local consumer example, not yet separately native-validated.

Create a retained `NativeComputePipeline` for repeated ordinary vec4 map/zip dispatches: both backends reuse their native compiled pipeline (Vulkan also retains pipeline/descriptor layouts), while binding ranges and transient descriptors remain checked per dispatch.

`copy_image_region` directly copies matching rectangles across one or more consecutive layers or one 3D box between distinct native shaped images. Validated origins and extents are passed to Metal and Vulkan; source and partial destination must be initialized. Full `copy_image` delegates to this path.

`upload_image_layers` submits consecutive tightly packed full layers of one mip in a single native command. Vulkan binds one multi-layer copy after per-layer transitions; Metal reuses one padded staging allocation and blit encoder for all slices. Volumes still use their single 3D subresource.

`read_image_layers` is the matching batched readback path. All requested subresources must be initialized; output receives only tight individual layer bytes after command completion, never padding. Vulkan one multi-layer copy / Metal one padded staging allocation.

Vulkan compressed texture families BC, ETC2/EAC, ASTC LDR are now enabled only on supporting adapters. The native format table uses exact VkFormat values. Full/partial copy and batched layer transfer use checked block counts. Metal BC, ETC2/EAC and ASTC LDR block allocation and block-row staging are implemented with their documented device/family guards and validated block-edge-clamped transfer sizes; the compressed edge path still needs local device validation.
