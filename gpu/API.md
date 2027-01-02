# Local public API guide

The package is `lutinrs-gpu`, imported as `lutinrs_gpu`. It is independent of the Android bridge, has no third-party Rust dependencies, and is not published on crates.io. For a local checkout add:

```toml
[dependencies]
lutinrs-gpu = { path = "../lutinrs/gpu" } # adjust to your checkout
```

In this workspace the relative path is `gpu/`. Generate exact current Rust signatures locally with `cargo doc -p lutinrs-gpu --no-deps --locked`. This crate-local guide and rustdoc are the discovery entry points; repository-wide `cargo api` integration is not yet wired by this branch.

## Platform selection

| Target | Native backend | Current boundary |
|---|---|---|
| Linux, Windows, Android | `Backend::Vulkan` | Runtime loader; resource and offscreen operations depend on actual driver/features. Linux offscreen-first. |
| macOS, iOS | `Backend::Metal` | System Metal framework; macOS has indexed adapter choice, iOS default. |
| Other platforms | none | explicit unsupported errors, no mock native device. |

```rust
use lutinrs_gpu::{Backend, GpuError};
use lutinrs_gpu::native_device::{AdapterChoice, NativeDevice};
fn open_native() -> Result<NativeDevice, GpuError> {
    let backend = if cfg!(any(target_os = "macos", target_os = "ios")) {
        Backend::Metal
    } else {
        Backend::Vulkan
    };
    NativeDevice::open_adapter(backend, AdapterChoice::Default)
}
```

A Vulkan loader version, physical device selection, successful compile, and native rendering execution are separate evidence. See [COVERAGE.md](COVERAGE.md) for concrete implementation versus contract boundaries.

## Main implementation API

The concrete facade is `lutinrs_gpu::native_device::NativeDevice`. Public owners are cloneable inside their owning thread; their native handles are private. Normal operations are synchronous and wait before returning or retaining uncertain work.

| Task | Entry points |
|---|---|
| Device | `open`, `open_adapter`, `backend` |
| Buffer | `create_buffer`, `create_buffer_with_placement`, `write_buffer`, `read_buffer`, `copy_buffer`, `copy_buffer_batch` |
| 2D color/depth textures | `create_texture`, `create_texture_view`, `upload_texture`, `read_texture`, `upload_texture_region`, `read_texture_region`, `clear_texture`, `clear_textures`, `copy_texture`, `copy_textures`, `generate_mips` |
| Shaped color images | `create_image`, `create_image_view`, `upload_image`, `upload_image_layers`, `read_image`, `read_image_layers`, `upload_image_region`, `read_image_region`, `copy_image`, `copy_image_region`, `generate_image_mips` |
| Sampling | `create_sampler` |
| Shader module owner | `create_shader` (does not attach arbitrary raw shaders to graph pipelines) |
| Graphics pipeline | `create_graph_pipeline`, `create_depth_graph_pipeline` |
| Draw | `draw_graph`, `draw_graph_batch`, `draw_depth_graph` |
| Compute | `dispatch_compute_map`, `dispatch_compute_zip` (bounded vec4 element map / zip only) |

Use `native_device::{BufferPlacement, ColorRegion, DrawRequest, DrawSpan, ColorTarget, DepthTarget, GraphBinding, GraphBindingResource, VertexBufferBinding, IndexBufferBinding}` for binding, draw and copy arguments. `GraphBindingResource::UniformAt` selects an aligned fixed uniform subrange (ordinary `Uniform` is offset zero). The owners expose descriptors, and graph pipelines expose the checked `RenderPlan`. Root exports include `BufferDescriptor`, `BufferUsage`, `Extent2d`, `TextureDescriptor`, `TextureFormat`, `TextureUsage`, `TextureCopyLayout`, `Backend` and `GpuError`.

## Typed shader creation

Import `lutinrs_gpu::shader::{Graph, Expr, Float, Float2, Float3, Float4}`. A graph owns all expressions; foreign graph handles are rejected.

- Input/constants: `input`, `constant`, `vec2`, `vec3`, `vec4`, `rgba`, `xyz`, `extract`, `swizzle`, `splat`.
- Math: `add/sub/mul/div/scale/negate`, `dot`, `cross`, `length`, `normalize`, `reflect`, `refract`, `clamp/mix/pow`, `min/max/step/smoothstep`, `abs/sign/floor/ceil/fract/sin/cos/exp2/log2/sqrt/inverse_sqrt`.
- Uniforms: `uniform/load_uniform`, `uniform_mat3/transform3`, `uniform_mat4/transform`. Scalar/vector uniform slot is 16 bytes; mat3 is 48 bytes and mat4 64 bytes, column-major padded columns.
- Sampling: `texture1d/sample_line` (fragment-only, single mip); `texture2d/sampler/sample/sample_lod`; `depth_texture2d/comparison_sampler/sample_depth`; `texture3d/texture_cube/sample_spatial_lod`; `texture2d_array/sample_array_lod` (fixed checked layer).
- Fragment derivatives: `derivative_x/derivative_y/fwidth` (fragment stage only).
- Stage outputs: `varying`, `vertex`, `vertex_points`, `fragment`, `fragment_pair`, `fragment_cutout`, `compute_map`, `validate_link`.
- Produced stage types expose `spirv()` and `metal()` plus input/binding metadata. The graph path validates resource types and compiled stage linkage before native use.

Construct color/depth graph state in `lutinrs_gpu::render_plan::{GraphRenderDescriptor, GraphDepthDescriptor, RenderPlan}` and fixed-function descriptors in `lutinrs_gpu::api`. These include sampler, view, vertex/instance layouts, draw ranges, blend, color/depth, attachment-only stencil state, depth bias, viewport and scissor. Depth-only creates no actual color attachment; MSAA resolves to an explicit separate single-sample color texture.

## Additional crate modules

| Module | Responsibility |
|---|---|
| `image` | Shape, format, block layout, image/view/region/copy descriptors and generic image contracts. Native shaped allocation covers uncompressed color and selected Vulkan feature-gated compressed formats. |
| `api` | Portable descriptor types, general device/encoder/surface traits. Generic implementation contracts are not all connected. |
| `command_state` | Render/compute/copy recording-state and range validation, retirement bookkeeping contracts. |
| `resource` | Typed generation-scoped resource identifiers and tables. |
| `surface_session` | Safe surface-generation and frame lease lifecycle; concrete native window/swapchain adapter remains pending. |
| `native_device` | Actual synchronous ordinary native graphics facade. |
| `shader` / `render_plan` | Typed graph lowering and validation. |

## Local ordinary examples

Run the following from the workspace root on a compatible native graphics host:

| Example | Demonstrates |
|---|---|
| `offscreen_plan` | Fixed device, buffer, clear and triangle probes |
| `persistent_resources` | Persistent owners and transfer operations |
| `graph_render` | Indexed/instanced draw, scissor |
| `textured_graph` | Uniform/mat4 and 2D color sampling |
| `depth_graph` | Consecutive depth+color draw with preserved initialized contents |
| `depth_only` | Vertex-only depth pass and later comparison sampling |
| `stencil_graph` | Write and preserve a stencil mask for a fullscreen color draw |
| `dual_color` | Two typed output colors to two native attachments |
| `blend_graph` | Native constant-alpha blending |
| `point_graph` | One-pixel typed vertex point primitives |
| `batch_graph` | One pass for shared-binding draw spans; device-local vertex input |
| `msaa_graph` | Separate single-sample resolve target |
| `mip_chain` | Native color mip generation and regional copy |
| `shaped_images` | Owned volume/array/cube subresource transfer and mip generation |
| `spatial_graph` | Volume/cube/fixed-layer array sampling |
| `shader_fixture` | Local generated SPIR-V/MSL fixture files |

```sh
cargo run -p lutinrs-gpu --example batch_graph
```

No example is a claim of validation on a physical Android/Windows/iOS device. The remaining native presentation, advanced texture/binding/compute formats, full asynchronous and heterogeneous encoder paths are explicit implementation gaps; refer to [COVERAGE.md](COVERAGE.md).

Vulkan cube-array image views require the optional `imageCubeArray` feature; native creation enables it only where the selected adapter reports support. `texture_cube_array/sample_cube_array_lod` uses a fixed cube index and checks the minimum six-face layer count.

Two-target independent blend/write-mask states are accepted on Metal and Vulkan adapters reporting `independentBlend`; unsupported Vulkan adapters explicitly reject mismatched attachment states before pipeline creation.

`texture1d_array/sample_line_array` samples a single-mip line array at a checked fixed layer (fragment stage only). Metal 1D-array subset view creation remains pending; use an identity/full view.

`sample_array_dynamic_lod` and `sample_cube_array_dynamic_lod` take a float graph index and a declared view-relative count. Non-finite indices select zero; finite ones clamp and floor before sampling. Binding validation requires the declared layer count (six layers per cube).

`sample_line_array_dynamic` uses the same bounded dynamic index contract for single-mip fragment line arrays.

Two-target multisample draws use one multisampled attachment and one distinct single-sample resolve per color output: `DrawRequest.resolve` and `ColorTarget.resolve`. Both attachments must match the pipeline samples and extent; preserve-color is not supported for the multisampled pass.

`Graph::select(ScalarComparison, a, b, when_true, when_false)` selects between evaluated float scalar/vector values with a scalar comparison, including in `compute_map`. It is not lazy branch control flow.

`fetch_texel2d(texture, x, y, mip)` reads a fixed unfiltered integer texel without a sampler, using view-relative coordinates/mip. Both shader stages merge required view dimensions and mip count; the draw rejects insufficient views before native submission.

`fetch_texel2d_dynamic` also accepts graph x/y with a declared rectangular prefix per mip, clamps/floors both, maps nonfinite to zero and checks the entire declared rectangle against the view before native binding.

`Graph::compute_zip_map` takes two corresponding vec4 input streams and produces one output stream. `NativeDevice::dispatch_compute_zip` validates both owned STORAGE ranges and distinct destination; Vulkan also checks both source arrays and output length inside the shader. No arbitrary element indexing.

`NativeDevice::create_compute_pipeline` returns a reusable `NativeComputePipeline`; `dispatch_compute_pipeline_map` and `dispatch_compute_pipeline_zip` reuse the compiled native pipeline and descriptor layout. Convenience dispatch methods still create one per call. Per-dispatch count buffers and Vulkan descriptor pools remain transient.

`copy_image_region` accepts matching consecutive layer ranges in a single submission after checking every source and partial destination subresource, in addition to one-layer rectangles and 3D boxes.

`fragment_colors` compiles 1–4 typed color locations in SPIR-V/MSL. Native render plans accept up to four contiguous output locations; mismatches are rejected.

Color locations 2 and 3 use `GraphRenderDescriptor.additional_colors` and `DrawRequest.additional_colors` (empty slices for the original one/two-output APIs). Each color has its own validated state and optional multisample resolve; no aliased render/resolve targets. Use `dual_color --four` or `dual_color --four --msaa` locally on supported hardware.

`fetch_texel2d_array` and `fetch_texel3d` read fixed integer texels without sampler filtering, checked against view-relative mip, dimensions and array layer counts. Cube texel fetch is not exposed because cube sampling uses a direction, not integer image coordinates.

`fetch_texel3d_dynamic` and `fetch_texel2d_array_dynamic` extend the same clamp-floor/nonfinite-to-zero bounded fetch contract to volume boxes and array rectangles/declared layers.

`SamplerDescriptor` now exposes all three address axes (`address_u/v/w`) and supports anisotropy 1..16 on Metal and Vulkan devices reporting `samplerAnisotropy`. Unsupported Vulkan adapters reject explicit >1 requests. The 1.0 spec guarantees at least 16 for the enabled feature; no broader device-property query is needed. Linear filtering remains required for anisotropy.

Vulkan compressed sampled/transfer 2D arrays and cube faces can use declared BC1/2/3/4/5/7, ETC2/EAC and all ASTC LDR block shapes when the selected device reports the matching family feature. Block-ceiling texel byte counts and aligned regions are checked; compressed mip generation is intentionally unavailable (upload precompressed mips). Metal supports BC formats on adapters reporting supportsBCTextureCompression, with block-aligned and mip-edge-clamped transfer sizes. Metal ETC2/EAC and ASTC LDR are also mapped, gated on Apple GPU family 2 for 2D arrays and single cubes; compressed ETC2/EAC/ASTC cube arrays remain explicit pending.

`TextureFormat` and shaped `ImageFormat` now admit packed `Rgb10a2Unorm` (10/10/10/2) and `Rg11b10Float` (11/11/10 unsigned floating point) through matching Vulkan/Metal formats. Each texel is four bytes; render, transfer and filtering still require native format support. RGB10A2 stores R in the lowest ten bits and A in the highest two bits on both backends.

Packed format references: [Metal RGB10A2](https://developer.apple.com/documentation/metal/mtlpixelformat/rgb10a2unorm), [Metal RG11B10](https://developer.apple.com/documentation/metal/mtlpixelformat/rg11b10float), [Vulkan VkFormat](https://docs.vulkan.org/refpages/latest/refpages/source/VkFormat.html).

Renderable/sampled `TextureFormat` additionally covers R8/RG8 UNORM, R16/RG16 float and R32/RG32/RGBA32 float, matching their native formats and byte sizes. Metal permits 32-bit float linear mip generation/filtering only on adapters reporting supports32BitFloatFiltering (unfiltered and nearest operations remain possible); Vulkan queries native format features.

`DrawRequest.stencil_reference` and `DrawSpan.stencil_reference` override the pipeline stencil reference per draw (None restores the pipeline default). Vulkan sets its dynamic stencil reference on both faces; Metal sets the encoder reference before the draw. The override is rejected without stencil state.

Additional `DrawSpan` values can independently override viewport and scissor (None restores the initial request's area). All areas are prevalidated against the attachment extent, and both native backends emit state updates only when coordinates differ, retaining the single pass/submission.

`DrawRequest.blend_constant` and `DrawSpan.blend_constant` optionally override finite [0,1] constant-color factors without rebuilding a pipeline; per-span None restores the initial draw constant, and state is updated only on changes. Depth-only pipelines reject blend overrides.

## Future scene/render coordinate contract (#185)

The three-scene crate's default camera uses GL-style clip depth `[-w,+w]`
and Y-up normalized device coordinates. This GPU crate's typed vertex graph
expects the Vulkan convention: positive-height viewport and clip depth
`[0,+w]`. Its Metal lowering already reverses clip Y to preserve the same
viewport convention.

Once the dependent realtime integration is unlocked, use one shared clip-space
conversion before the GPU graph output:
- GL camera clip `(x,y,z,w)` -> `(x,-y,(z+w)/2,w)`.
- A scene camera already using ZeroToOne depth -> `(x,-y,z,w)`.
- Do not perform a second scene-side Y flip specifically for Metal; the current
  Metal vertex lowering already applies the backend conversion.

This is the agreed contract, not a connected scene integration. Before relying
on it, validate on the local renderer: depth clear/compare conventions (including
reversed depth if later implemented), face winding/cull behavior, pick/ray
unprojection, viewport/scissor coordinate orientation, and image-row orientation
on both native backends. The #185 window/scene integration remains gated.

`TextureFormat::Depth16Unorm` adds two-byte depth attachments and comparison sampling on native devices supporting D16. Metal uses the documented Apple2/Mac2 capability floor; depth bias on older Apple2 hardware is conservatively rejected as documented by Apple: [Depth16Unorm](https://developer.apple.com/documentation/metal/mtlpixelformat/depth16unorm).

`TextureFormat::Depth24Stencil8` selects the four-byte depth/stencil format when native format support permits. The same conservative attachment-only, one-mip/single-sample restriction applies as D32S8. Metal requires its documented depth24-stencil8 support property; unsupported adapters fail explicitly.

`fetch_depth2d` / `fetch_depth2d_dynamic` read scalar depth texels without comparison filtering; the same checked view bounds and dynamic clamp-floor apply as color texel reads. Vulkan extracts the first component of its texel fetch; Metal reads its typed depth texture. Combined stencil formats remain attachment-only.

Additional typed scalar/vector material math: `tan/asin/acos/atan/atan2`, `sinh/cosh/tanh`, `exp/log`, `trunc/round_even`, `distance/face_forward`, `fma`. Graphics and bounded element compute lower through GLSL.std.450 and corresponding MSL functions; domain/precision remain the native math contract.

`vertex_uint_input_as_float<T>` accepts Uint32 / Uint32x2 / Uint32x4 native attributes and explicitly converts them into float graph values (useful for small bone/material indices). Layout validation checks unsigned source type and lane count; no implicit integer-to-float conversion. Above 2^24, float32 may round; general integer math and dynamic indexing of resources are not supplied by this entry.

`uniform_mat4_array(binding,count)` and `transform_palette_at/transform_palette_dynamic` provide a bounded 1–256 matrix palette (64 bytes each, std140 column-major with 16-byte matrix stride; equivalent MSL inline array). Fixed out-of-range indices are rejected; dynamic index clamps/floors and treats nonfinite as zero. Existing aligned uniform-binding checks require the entire declared palette. This is a generic graphics transform building block, not a scene skinning implementation.

`textured_graph --palette` exercises the actual unsigned vertex attribute plus dynamic two-matrix uniform palette with a zero matrix at slot 0 and identity at slot 1. This optional local consumer mode has not been run manually in the cloud.

The mat4 palette limit is 256 (16 KiB, Vulkan's guaranteed minimum maxUniformBufferRange); `uniform_mat3_array` / `transform3_palette_at/dynamic` add 1–256 column-major 48-byte mat3 slots for normal transforms. Both share the checked index/descriptor contract. No arbitrary storage or resource indexing.
 See [Vulkan required limits](https://docs.vulkan.org/refpages/latest/refpages/source/Required_Limits.html) for the guaranteed uniform range.

`clear_textures(&[ColorClear { texture, mip, color }])` clears up to 64 distinct initialized-or-new subresources after full owner/usage/finite-color validation, in a single native submission. Repeated subresource is rejected; each completed mip initialization is tracked. `clear_texture` uses the same implementation.

Packed vertex attributes `Uint8x4`, `Uint16x4`, `Unorm16x4`, `Snorm16x4`, `Float16x2`, `Float16x4` use the native Vulkan/Metal vertex descriptors; unsigned input is widened to uint before explicit graph float conversion, and normalized/half attributes are fetched as float vectors. Existing Uint32 variants now have native vertex format mappings as well. Stride/offset are deliberately still four-byte aligned. Source contracts: [VkFormat](https://docs.vulkan.org/refpages/latest/refpages/source/VkFormat.html), [MTLVertexFormat](https://developer.apple.com/documentation/metal/mtlvertexformat). Local rendering checks pending.

`DrawSpan::geometry` can override all vertex streams and choose indexed/non-indexed geometry independently within the same shared render pass; `None` restores initial request geometry. Each span is independently range/index validated before encoding, and backend owner checks and synchronous completion retention include every override. Material bindings/pipeline/attachments are still shared. Local mixed indexed/non-indexed rendering validation pending.

`uniform_vec4_array` provides 1–1024 (16-byte stride, 16KiB max) material/color parameter entries with `load_vec4_at` and clamped/floored `load_vec4_dynamic`. Native descriptor ranges and uniform binding ownership use the same checked contract as matrix palettes. No arbitrary storage indexing. Local validation pending.

`copy_textures(&[ColorCopy])` batches 1–64 independent color regions in one native blit encoder/command submission. The full batch is validated before encoding; source and destination subresources cannot repeat, and partial destinations must already be initialized. `copy_texture` delegates to the same path. Cascading and overlapping copies are intentionally not admitted.

Compressed image formats now include BC1 RGB opaque (Vulkan only; Metal explicitly rejects), existing BC1 RGBA via `Bc1Unorm/Bc1Srgb` or `BC1_RGBA_UNORM/BC1_RGBA_SRGB`, BC2 linear/sRGB, BC4 R-unorm, ETC2 RGB8A1 linear/sRGB, and all fourteen ASTC LDR block shapes in linear/sRGB. Block layout, per-mip payload validation and native compression-family capability checks are shared. No reinterpretation of RGB as RGBA, KTX orientation conversion, color-space conversion, ETC1/PVRTC mapping, or CPU decode is implicit. ETC/ASTC cube-array exclusion remains. Metal permits edge partial blocks when the validated copy region reaches its mip boundary; row sizes remain rounded to complete blocks. [Vulkan format](https://docs.vulkan.org/refpages/latest/refpages/source/VkFormat.html) and [Metal pixel format](https://developer.apple.com/documentation/metal/mtlpixelformat) contracts.

Metal compressed upload/readback/native copy now accepts the documented edge-clamped sizes, including mips smaller than a compression block. Both source and destination `ImageRegion::validate` keep interior partial blocks illegal; staging still rounds physical block rows and keeps the padding private. [Metal buffer to texture](https://developer.apple.com/documentation/metal/mtlblitcommandencoder/copy(from:sourceOffset:sourceBytesPerRow:sourceBytesPerImage:sourceSize:to:destinationSlice:destinationLevel:destinationOrigin:)), [texture to texture](https://developer.apple.com/documentation/metal/mtlblitcommandencoder/copy(from:sourceSlice:sourceLevel:sourceOrigin:sourceSize:to:destinationSlice:destinationLevel:destinationOrigin:)). Device validation pending.

`upload_image_regions(&[ImageUpload { region, bytes }])` batches 1–64 non-repeating destination subresources across mips/layers for one image. The input stays tight without container reordering, validated in full before any native operation; Vulkan uses one block-compatible aligned staging allocation and a multi-region copy command, Metal uses one private padded staging allocation and one blit encoder. Partial destination regions still require initialized contents. The older single-region and full-layer APIs delegate to this path. Local execution pending.

`read_image_regions(&mut [ImageRead { region, output }])` provides symmetric independent multi-mip/layer readback into caller-owned tight slices. Source initialization and no repeating subresource are checked before recording, one staging and one native submission on each backend; staging padding is never exposed. Existing single-region/layer read uses the same path. Device validation pending.

`copy_image_regions(source, destination, &[ImageCopyRegion])` copies independent mip/layer regions of two distinct matching shaped images in one native command submission, without CPU staging. Regions and initialized state are all prevalidated. The single-copy API delegates here; repeated source/destination subresources and aliasing are rejected. Local validation pending.

`ImageFormat::Rgb8Unorm/Rgb8Srgb` are true three-byte RGB formats on Vulkan where the exact native format query permits them, without opaque-alpha expansion or sRGB aliasing. The common region staging alignment uses 12 bytes for three-byte texels and 16 for other admitted formats. Metal conservatively returns Unsupported for both RGB8 variants; caller may choose an explicit RGBA8 conversion with alpha one, not an implicit reinterpretation. RGB8 device compatibility and transfer checks remain local validation items.

`GraphBindingResource::ShapedTexture` now also accepts a 2D `NativeImageView` for ordinary `ColorTexture2d` bindings, including feature-gated compressed BC/ETC/ASTC images. All sampled mips/layers must be initialized and the view dimension must match the shader. Compressed unfiltered texel-fetch is conservatively rejected, sampled filtering remains native-capability-gated. `textured_graph --bc1` is a local solid-green original-block example; not run manually.

`ImageDescriptor::with_srgb_views()` explicitly opts into compatible RGBA8 linear/sRGB or BGRA8 linear/sRGB reinterpretation. `create_image_view_with_format` and `NativeImageView::format` expose the actual view interpretation; no upload conversion or cross-order/channel reinterpretation occurs. Vulkan mutable-format allocation is opt-in (may affect format-specific optimizations), and sampled capability checks use the view format. Metal uses its compatible native texture view. Only explicitly listed exact linear/sRGB partners are supported (see compressed-view extension below); other format families and KTX orientation reinterpretation are not implied. Local color validation pending.
 The optional `textured_graph --srgb-view` sample reads a mid-tone value from a compatible sRGB view into a linear target (expected roughly 55 from 128); this local validation has not been manually run.
 Metal omits unnecessary PixelFormatView usage for same-layout views and linear/sRGB pairs, consistent with [Apple's usage contract](https://developer.apple.com/documentation/metal/mtltextureusage/pixelformatview).

Typed `sample_grad` and `sample_bias` on ordinary 2D sampled images expose explicit coordinate derivatives and implicit LOD bias in fragment graphs only. Both lower directly to SPIR-V image operands and MSL gradient2d/bias; no arbitrary shader source. [SPIR-V image instruction contract](https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html) and [Khronos SPIRV-Cross MSL backend](https://github.com/KhronosGroup/SPIRV-Cross/blob/main/spirv_msl.cpp) were checked for the target syntax. Comparison/depth gradients/bias and cube gradient nuances remain outside the admitted subset. Local runtime validation pending.

`clear_depth_texture(DepthTarget)` clears a depth-only or combined depth/stencil attachment without shaders, vertices or copy usage. Vulkan records a clear-only native depth render pass; Metal uses a load-clear/store depth/stencil render encoder. Values, mip and usage are checked, ownership remains valid until completion, then initialization is tracked. This supports ordinary multisample depth attachments where the original allocation was admitted. Local validation pending.
 `depth_only --clear-only` samples the independently cleared depth value in a subsequent color pass; optional local example, not manually run.

`DrawSpan::bindings` opts into a complete per-span typed material override (up to 64 overrides per batch); `None` restores initial request bindings. Every set is validated against the same pipeline and attachments before encoding. Vulkan prepares independent descriptor sets and deduplicates native image layout transitions across all sets before the pass; Metal rebinds typed slots when needed. All referenced objects survive completion. Shared pipeline/attachments remain mandatory, general arbitrary encoder pending. Local validation pending.
 `textured_graph --span-material` changes a uniform material on the left scissor and restores initial bindings on the right, giving a partially green triangle for local validation.

`Graph::compute_image_map` now lowers a typed one-vec4-in/one-vec4-out ordinary RGBA8 same-coordinate image transform to bounded SPIR-V/MSL, 8×8 groups, actual source/destination image bounds checked in the shader. NaN maps to zero and normalized output clamps 0..1. No arbitrary coordinates, native handles, bindings or shader source are admitted. Native dispatch is now connected for this fixed small subset; general storage-image resources and arbitrary compute remain pending. [SPIR-V image instructions](https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html).

For this bounded map, create separate `TextureUsage::STORAGE` RGBA8Unorm single-mip, single-sample textures, initialize the source, then use `create_image_compute_pipeline` / `dispatch_image_compute_pipeline` (or the one-shot `dispatch_image_compute`). Vulkan exact storage-format/queue checks and fixed storage descriptors, GENERAL layout compute access transitions, and completion ownership; Metal independent read/write textures with Apple2/Mac2 family guard and fixed 8×8 compute dispatch. The existing color read/sample paths can consume initialized output. Same-image alias, invalid formats, mismatched bounds, extra mips and uninitialized sources fail. No `access::read_write`, atomics, arbitrary indexing, storage buffers outside existing graph subset, or general shader interface. Device validation pending. See [Apple texture usage](https://developer.apple.com/documentation/metal/mtltextureusage) and [Vulkan storage image formats](https://docs.vulkan.org/guide/latest/storage_image_and_texel_buffers.html).
 Optional local `storage_image` consumer performs an original 9×7 alpha-premultiply with padded 8×8 dispatch and checks resulting tight readback, but has not been manually run.

`Graph::compute_image_zip_map` and `dispatch_image_compute[_pipeline]_zip` combine two distinct initialized RGBA8 source textures into a third matching destination (e.g. color/mask compositing) with fixed three native bindings. All three actual extents are shader-guarded, source count validated, and no image aliasing or arbitrary coordinate/index allowed. Native validation pending.

Typed float varyings now have explicit `Interpolation::{Perspective, Flat, NoPerspective}` through `varying_interpolated` and matching `input_interpolated`; native SPIR-V decorations and MSL fragment attributes reflect the chosen policy. Link validation includes interpolation; vertex attributes/compute inputs cannot advertise it. Default remains perspective-correct. Flat values depend on native provoking-vertex rules, so cross-backend exact flat primitive parity must be checked locally. Centroid/sample interpolation not admitted. References: [SPIR-V spec](https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html), [Metal shading language](https://developer.apple.com/metal/Metal-Shading-Language-Specification.pdf).

Implicit fragment LOD for ordinary volume/cube and fixed/bounded dynamic 2D/cube array samples (`sample_spatial`, `sample_array`, `sample_cube_array`, `sample_array_dynamic`, `sample_cube_array_dynamic`) now complements the explicit `_lod` APIs. Both use the same validated shape/layer bounds and native sample lowering; vertex graphs still require explicit mip level. Local validation pending.

Typed view-relative base texture extent queries (`texture_extent*`, including 1D, 2D/depth, volume, array, cube and cube-array) return float dimension values. Array last component is layer count or cube count as appropriate. SPIR-V ImageQuery/size-at-level-zero and Metal get_width/get_height/get_depth/get_array_size use the actual bound view; no arbitrary mip, external resource, or texel read. Available to ordinary vertex and fragment graphs; local device validation pending.

Ordinary color samplers can choose `AddressMode::ClampToBorder` per axis and `BorderColor::{TransparentBlack, OpaqueBlack, OpaqueWhite}`. Vulkan uses core predefined float borders; Metal admits documented macOS support conservatively on Mac2 and returns Unsupported on iOS or unconfirmed families. Border comparison samplers/custom colors are not admitted. Existing default remains clamp-to-edge and transparent-black unused border. [Vulkan sampler address](https://docs.vulkan.org/refpages/latest/refpages/source/VkSamplerAddressMode.html), [Metal border color](https://developer.apple.com/documentation/metal/mtlsamplerbordercolor).

`texture_levels2d`, `texture_levels2d_array`, `texture_levels_spatial`, `texture_levels_cube_array`, `texture_levels_depth2d` query actual sampled-view mip counts as float graph values (`OpImageQueryLevels` / MSL `get_num_mip_levels`). 1D views in the admitted subset are always single-level. No arbitrary resource query or external pointer. Local validation pending.

`sample_depth_level_zero` adds fixed explicit LOD zero depth comparison, useful for shadow-map sampling without implicit derivative LOD. Both backends use actual level-zero comparison instructions (SPIR-V DrefExplicitLod and MSL constant level(0)); fragment-only conservatively, no dynamic comparison bias or gradient. The constant-zero restriction avoids silently degrading macOS comparison LOD. Optional `depth_only --level-zero` local sample. [Khronos SPIR-V comparison instructions](https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html) and [Khronos MSL backend comparison limitations](https://github.com/KhronosGroup/SPIRV-Cross/issues/796).

`create_graph_pipeline_mode(descriptor, PolygonMode::Line)` adds ordinary one-pixel wireframe rasterization for triangles/triangle strips. Vulkan enables only reported `fillModeNonSolid` and returns Unsupported otherwise, setting PolygonModeLine in the pipeline. Metal uses native setTriangleFillMode lines on conservatively admitted Apple2/Mac2; default Fill is unchanged. No arbitrary raster state or wide lines. Exact edge coverage can differ by backend; local validation pending. [Vulkan polygon mode](https://docs.vulkan.org/refpages/latest/refpages/source/VkPolygonMode.html), [Metal triangle fill](https://developer.apple.com/documentation/metal/mtlrendercommandencoder/settrianglefillmode(_:)).

`StencilState::back_masks` optionally supplies independent back-face read/write masks and reference alongside the front/shared values. Both native pipelines configure separate face state and restore separate references between spans; an existing per-draw/per-span shared reference override intentionally sets both. `None` preserves old shared behavior. Ordinary depth/stencil attachment constraints remain. [Metal separate reference](https://developer.apple.com/documentation/metal/mtlrendercommandencoder/setstencilreferencevalues(front:back:)), [Vulkan stencil reference](https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdSetStencilReference.html). Local validation pending.

`vertex_points_size(position, varyings, 1..=32)` provides ordinary fixed-size point sprites, native SPIR-V PointSize/MSL point_size. Vulkan enables reported `largePoints` and rejects larger-than-one requests otherwise (portable limit well below guaranteed supported range); Metal gates larger points conservatively to Apple2/Mac2. Point-size greater than one is rejected for non-point topologies. Existing vertex_points remains one pixel; raster coverage may vary, local device validation pending. [Vulkan required limits](https://docs.vulkan.org/refpages/latest/refpages/source/Required_Limits.html).

`Graph::point_coord()` adds native normalized point-sprite fragment coordinates (`PointCoord` in SPIR-V, `point_coord` MSL) as Float2. Render plan rejects nonpoint topology (avoids undefined built-in values), vertex/compute graphs reject it, and no external data is admitted. Exact edge/orientation conventions should be validated locally. [Vulkan PointCoord](https://docs.vulkan.org/refpages/latest/refpages/source/PointCoord.html), [Metal shading language](https://developer.apple.com/metal/Metal-Shading-Language-Specification.pdf).

`fragment_position()` returns native window-relative x/y, normalized depth, reciprocal clip-w, and `front_facing()` returns a 0/1 float face flag for ordinary two-sided shading. SPIR-V FragCoord/FrontFacing and MSL position/front_facing are fragment-only; vertex and compute reject these builtins. Native viewport/orientation conventions still need local parity validation. [Khronos built-ins](https://docs.vulkan.org/glsl/latest/chapters/builtins.html) and [Metal shading language](https://developer.apple.com/metal/Metal-Shading-Language-Specification.pdf).

### Absolute draw indices in vertex graphs

`Graph::vertex_index_as_float` and `Graph::instance_index_as_float` expose ordinary vertex/instance identifiers: Vulkan VertexIndex/InstanceIndex and Metal vertex_id/instance_id. They include the validated first/base offsets, are vertex-only, and convert to f32 (integer values through 2^24 exactly; larger identifiers may round). Indexed geometry still requires nonnegative checked effective vertex indices. These are shader values, not generic resource addresses. For local offscreen acceptance use `cargo run -p lutinrs-gpu --example point_graph -- --ids` (nonzero first instance, vertex-id colors); inspect exact different colors if validating an implementation. No native runtime result is implied by the source.

### One color plus custom fragment depth

`Graph::fragment_depth(color, depth)` produces a typed one-color output with `FragDepth` / `[[depth(any)]]`. The normalized depth is clamped to 0..1; NaN and either infinity become 1, independently of the compare function. No early-depth assumption is made. The admitted render plan requires an owned writable single-sample depth attachment and rejects raster depth bias; other combinations are not exposed here. `cargo run -p lutinrs-gpu --example depth_graph -- --custom-depth` is a local acceptance probe in which custom depth reverses the overlap order; no test result is implied.

### Compressed linear/sRGB compatible views

`ImageFormat::srgb_pair` and `ImageDescriptor::with_srgb_views` now admit exact linear/sRGB partners in BC1 RGB (Vulkan only), BC1 RGBA, BC2, BC3, BC7, ETC2 RGB and punch-through/full alpha, all fourteen ASTC-LDR block sizes, as well as RGB8 (Vulkan only), RGBA8 and BGRA8. No format family, block dimensions, RGB/alpha layout or bytes are silently converted. The declared image usage must be sampled and single-sample; Vulkan keeps its opt-in mutable format flag and exact sampled/filter capability checks, Metal uses its documented exact compressed linear/sRGB pairing with the existing format-family gates and no unrelated reinterpretation usage bit. Native view creation can decline unavailable configurations. Local sample: `cargo run -p lutinrs-gpu --example textured_graph -- --bc1-srgb` tests a gray BC1 block color-space view; runtime unverified.

### Batched independent depth/stencil clears

`NativeDevice::clear_depth_textures(&[DepthTarget])` validates 1–64 independently addressed owned depth/stencil subresources before recording and uses a single native submission containing per-subresource clear-only render passes. Depth values must be finite in [0,1], and a non-zero stencil clear requires a stencil aspect. No copy usage or shader is required. Duplicate image/mip aliases are rejected, and completion retains all resource owners and updates initialization state only for the actual completion result. Existing single-target clear delegates here. `depth_only --clear-batch` locally checks separate 0.2/0.8 attachment values with the same depth comparison shader; source-only here.

### Shader periodic arithmetic and 1D view levels

`Graph::mod_floor` and `rem_trunc` are componentwise SPIR-V FMod/FRem and equivalent MSL floor/trunc expressions. They differ for negative inputs (e.g. -1.5 and divisor 1 return 0.5 and -0.5). Normal finite operands and nonzero finite divisors are the portable domain; GPU floating-point approximation near integer boundaries is not bitwise guaranteed. `texture_levels1d` and `texture_levels1d_array` complete sampled-image view mip queries: Vulkan uses the actual image query; the admitted Metal 1D and 1D-array allocations are restricted to one mip, so that lowering is a constant one. `spatial_graph --line-levels` is an optional local check; not run here.

### Native sampled color channel views

`image::ViewSwizzle([ViewChannel;4])` selects a color component or constant zero/one for each RGBA output component without re-uploading data; `NativeDevice::create_image_view_with_swizzle` and `NativeImageView::swizzle` preserve explicit format and channel metadata. Nonidentity views require a sampled single-layer 2D color image; shape-changing and storage/depth use are deliberately not admitted. Vulkan uses `VkComponentMapping`; Metal uses the fixed public four-byte swizzle structure and selector guarded by Apple2/Mac2 support. The existing source-format capability and compatible sRGB view rules still apply. Nonidentity views plus border samplers are conservatively rejected in the same graph binding set, avoiding undefined combinations across platforms. Local `textured_graph --swizzle` should output [200,0,9,255] from [9,200,50,80]; native execution unverified here.

### Depth-only alpha cutout (foliage and mask silhouettes)

`Graph::depth_cutout(alpha, threshold)` emits an ordinary fragment coverage stage with no color outputs and no replacement depth. `NativeDevice::create_depth_cutout_graph_pipeline(GraphDepthDescriptor, &fragment)` uses this stage for alpha-tested depth geometry (including ordinary sampled texture alpha and typed uniforms/varyings). It requires writable single-sample depth, no stencil; geometry and all resources are checked as for existing depth draws. Fragments with alpha below the threshold are discarded, others retain raster depth. Opaque depth-only pipelines still omit the fragment stage entirely. `depth_only --alpha-cutout` uses an app-owned original transparent mask and should leave the clear depth visible to the existing comparison pass; local execution pending.

### Raw scalar depth sampling

`Graph::sample_depth_value` and `sample_depth_value_level_zero` sample an initialized ordinary depth view with a noncomparison `Sampler`, returning normalized depth as a scalar (not a pass/fail comparison). Implicit LOD is fragment-only; explicit base level can also be used in vertex graphs. Existing depth aspect, ownership, sampling usage, initialization, no render-target feedback and native filter capability checks remain in force. No new image/resource address path is exposed. `depth_only --raw-depth` locally compares the actual sampled scalar to 0.5 with typed arithmetic (can combine with `--clear-batch`); source-only here.

### Batched regular 2D texture upload

`ColorUpload { region, bytes }` with `NativeDevice::upload_texture_regions(texture, uploads)` uploads 1–32 distinct mip regions of one owned single-sample color texture in one native submission and one aligned staging allocation. Inputs are exact tightly packed rectangles; partial updates require initialized mip contents. Duplicate mip entries are rejected, and native state is updated from completion only. Vulkan aligns offsets to 16 bytes and records one copy-region array; Metal places each 256-byte-padded image in the shared staging buffer and records one blit encoder. Prior single-region upload delegates here. `mip_chain --upload-batch` validates four distinct independently supplied colors locally; no cloud run.

### Batched regular 2D texture readback

`ColorRead { region, output }` and `NativeDevice::read_texture_regions(texture, reads)` perform the symmetric 1–32 distinct mip readback with checked exact output lengths and initialized sources. One aligned staging allocation/submission, synchronized before exposing any bytes; only tight regions are copied, not GPU row padding. Vulkan records transfer-to-host dependency; Metal waits for completion then copies validated rows. A CPU mapping error after successful submission can leave earlier output entries populated. Existing single-region read delegates to this path. The `mip_chain --upload-batch` local sample now uses both batch APIs and exact independent color comparison; cloud execution pending.

### Signed normal maps and HDR compressed color formats

Exact native formats include `Bc4Snorm`, `Bc5Snorm`, `Bc6hUfloat`, `Bc6hSfloat`, `EacR11Snorm`, and `EacRg11Snorm`. Existing Vulkan and Metal compression-family gates and exact format capability checks apply; native block geometry is 4×4, 8 bytes for one-channel BC4/EAC R11 and 16 bytes for BC5/EAC RG11/BC6H. Signed/unsigned and HDR values are distinct and have no sRGB-pair alias. The sampled graph exposes the actual values as floats, not normalized unsigned conversions. CPU decompression and ASTC-HDR are not implied. `textured_graph --bc4-snorm` uses an original -64/127 constant block and maps it to a display value near 63; local native check pending.

### Noncompressed normalized shaped textures

Sampled/transfer `ImageFormat` now includes `R8Snorm`, `Rg8Snorm`, `Rgba8Snorm`, and 16-bit normalized R/RG/RGBA signed and unsigned. Storage byte widths are exact (1/2/4, 2/4/8), with no signed/unsigned alias or sRGB conversion. Vulkan queries exact format capabilities; Metal gates the added normalized formats conservatively to Apple2/Mac2 per the format feature tables. These are shaped sampled/transfer images, not a claim of new render-target/storage support. `textured_graph --r16-snorm` samples an original signed 16-bit value near -0.5; local execution pending.

### Four-tap depth comparison gather for ordinary shadow filtering

`Graph::gather_depth_comparison_average` uses the native base-level 2×2 compare gather (SPIR-V `OpImageDrefGather`, MSL `gather_compare`) followed by an equal-weight dot. The scalar result is the average of four comparisons, independent of the native lane ordering. Fragment-only; no offsets, arbitrary indexing or generalized compute sampling. Existing comparison sampler/depth view capability and ownership checks remain. `depth_only --clear-batch --depth-gather` locally checks two constant depth values (0.2/0.8); not run here.

### Fixed-offset 2D texture sampling

`Graph::sample_offset` and `sample_offset_lod` sample an ordinary typed 2D color view with a small compile-time integer texel offset per axis (-4..4), relative to the selected mip. No dynamic texel-offset instruction or arbitrary memory/address path is provided. Vulkan uses `ConstOffset` (plus `Lod` when explicit); Metal uses the fixed texture sample-offset argument. Implicit LOD is fragment-only, explicit LOD can be used in vertex/fragment. Existing sampler addressing and resource validation apply. `textured_graph --sample-offset` samples the adjacent green texel from an original four-color image rather than the red origin; local execution pending.

### Fixed view-relative mip dimension queries

`texture_extent2d_at`, `texture_extent2d_array_at`, `texture_extent3d_at`, `texture_extent_cube_at`, `texture_extent_cube_array_at`, and `texture_extent_depth2d_at` accept a constant view-relative mip in 0..31. They use native Vulkan ImageQuerySizeLod and Metal size-at-level queries; array/cube counts remain layer metadata. The typed binding records a separate `minimum_query_mips` and validates it against the selected view (merged across shader stages), independent of unfiltered texel fetch requirements. This admits metadata queries for compressed images without permitting compressed texel fetches. Native 1D stays single-level. `textured_graph --extent-mip` locally checks the 1×1 mip of a 2×2 texture; native execution pending.

### Native byte-pattern buffer fills

`NativeDevice::fill_buffer` and `fill_buffer_regions(&[BufferFillRegion])` clear or initialize 1–4096 disjoint nonempty four-byte-aligned subranges of one owned COPY_DESTINATION buffer, without CPU staging allocation. The value is an ordinary byte repeated across the range; Vulkan repeats it in a 32-bit `vkCmdFillBuffer` word, Metal uses its native byte-range blit fill. Full-range and partial fills support existing host-visible/private allocations, are synchronous, and preserve bytes outside the declared ranges. Owner/range/usage/overlap checks and transfer completion/dependency are retained. `persistent_resources --fill` checks a small device-local zero-initialized buffer with independent 0xa5/0x3c/0xff ranges; local execution pending.

### Batched ordinary buffer byte uploads and readbacks

`BufferWrite` / `BufferRead` and `NativeDevice::write_buffer_regions` / `read_buffer_regions` admit 1–4096 nonempty bounded byte spans of one owned buffer. Writes must be disjoint; device-local writes use four-byte alignment and one packed staging allocation plus one native copy batch. Device-local reads align the copied span outward internally, validate the entire aligned range, pack staging destinations without overlap, and expose only the requested bytes. Host-visible buffers use the existing checked direct map operations. No external buffer import, address, or arbitrary resource access is exposed. `persistent_resources --buffer-batch` checks independent writes and unaligned reads in a small original 32-byte device-local buffer; source-only here.

### Exact portable uniform packing

`uniform::{UniformData, uniform_bytes, pack_uniform_into, pack_uniform}` encode a typed graph `BindingKind` into the actual native uniform ABI. Scalar/vectors and each matrix column occupy a 16-byte slot; columns are explicitly supplied in column-major order. Mat3/mat4 and bounded arrays/vec4 palettes enforce their exact shape/count; zeroed padding and preserved f32 bit patterns prevent accidental uninitialized bytes or implicit transpose. The caller may pack directly into an exact existing slice; validation precedes modifying it. `textured_graph` uses the packer for matrix and tint data instead of handwritten byte flattening. Native examples not manually run here.

### Aligned shared uniform staging arena

`uniform::UniformArena::new(maximum)` builds up to 4096 exact typed binding ranges in a bounded 16 MiB CPU byte block. Each `push` returns `UniformRange` with a 256-byte-aligned offset compatible with `GraphBindingResource::UniformAt`; all gap/padding bytes are zero. `upload(device, placement)` creates one owned native UNIFORM|COPY_DESTINATION allocation and writes the packed bytes once (private allocation uses the existing staging transfer). It does not expose raw addresses or require binding indices to be globally unique. `textured_graph` now shares a device-local uniform buffer between matrix and tint, preserving distinct offsets/ranges; this is source-only until normal automatic/native acceptance.

### Fixed-index primitive restart for strip geometry

`NativeDevice::create_graph_strip_restart_pipeline` enables ordinary LineStrip/TriangleStrip restart on a color pipeline. `u16::MAX` / `u32::MAX` are restart markers only for this mode, excluded from actual referenced-vertex scans; the portable baseline requires base_vertex=0 on indexed restart draws. Vulkan enables fixed restart in input assembly, Metal uses its documented fixed index sentinel. On Metal a sentinel in ordinary disabled-restart draws is rejected instead of silently being treated differently; ordinary Vulkan nonrestart still interprets it as a normal index with full range validation. No custom restart values, list restart or indirect draws are added. `graph_render --restart` locally checks separated strips and clear gap using original synthetic geometry; not run here.

### Uniform arena in-place material updates

`UniformArena::replace(range, data)` repacks one previously allocated exact binding without moving other bindings. The returned range carries a private arena identity and must exactly match its registered kind/size/offset; altered/foreign ranges fail before modification. `upload_ranges(device, buffer, ranges)` writes selected valid disjoint ranges through the ordinary buffer write batch, with COPY_DESTINATION/UNIFORM and owner/range checks. It permits one native staging/submission for multiple dynamic uniform updates without re-allocating the persistent GPU uniform buffer. `textured_graph --uniform-update` locally changes the tint to black and reuses both pipeline and already uploaded arena; no cloud execution here.

### Native Win32 surface/device opening (WSI stage one)

On Windows, `win32_window::Win32Window` creates and retains only an application-owned window, with thread-bound ownership, scoped message polling and client-size/hidden/minimized checks. `NativeDevice::open_win32(window, choice)` creates a real VkSurfaceKHR and a Vulkan device with only the required surface/Win32-surface/swapchain extensions; it selects a single graphics queue family that also supports presentation to that exact surface. The private lease prevents multiple surface owners for one HWND and ensures the surface is destroyed before the window and Vulkan instance. `window_extent()` returns the live client extent or unavailable. This stage does not yet create/acquire/present swapchain images. `win32_surface` is a local native surface-opening example, not a tested display result. Existing offscreen opening remains extension-free.

### Win32 swapchain baseline
`NativeDevice::create_win32_surface`, `NativeWin32Frame::{configuration,clear}` and `SurfaceSession` now connect the owned Win32 Vulkan window to an actual swapchain, bounded acquire fence, synchronous full-color clear and queue present. `win32_present` is a local opt-in example. Exact RGBA8/BGRA8 surface format, present mode, alpha, transfer destination capability and extent are required; unsupported configurations error, resize reconfigures, discarded frames retire the chain. No general rendered-image transfer or Windows runtime validation at this checkpoint.

Win32 `NativeWin32Frame::copy_from` also submits a full same-format, same-extent, initialized single-sample COPY_SOURCE offscreen color mip, transitions it and the acquired swapchain destination, then presents without host pixel conversion. The source remains TRANSFER_SRC until its next tracked operation. Validation and ambiguous-completion quarantine retain both owners.

### Android application-owned presentation
`android_window::AndroidWindow::retain_app_window` is the explicit unsafe app-lifecycle boundary, with retained NDK reference and invalidation. `NativeDevice::open_android`, `create_android_surface`, `NativeAndroidFrame::{clear,copy_from}` use actual `VK_KHR_android_surface` and shared swapchain implementation. Caller must stop/drop frame/session/device upon native-window destruction and pass a newly created app window for recreation. No foreign windows, JNI app dependency, or runtime validation; RGBA/BGRA format and device-reported WSI capabilities are still exact. See https://developer.android.com/ndk/reference/group/a-native-window and https://docs.vulkan.org/refpages/latest/refpages/source/VkAndroidSurfaceCreateInfoKHR.html .

### Apple application-owned presentation
`MetalLayerWindow::retain_app_layer` is an explicit unsafe boundary for the app's live CAMetalLayer, retained and claimed exclusively. `NativeDevice::create_metal_surface` uses actual drawable configuration and availability, `nextDrawable` (timeout enabled where available), exact BGRA8 drawable dimensions/format, native render-pass clear/blit, command-buffer `presentDrawable:` and completion. `NativeMetalFrame::{clear,copy_from}` accept a single complete write. Caller owns the macOS/iOS view lifecycle and supplies pixel dimensions, must invalidate/drop frame/session on removal; FIFO/BGRA8 only, no implicit window discovery. Apple compilation/runtime not validated here. https://developer.apple.com/documentation/quartzcore/cametallayer and https://developer.apple.com/documentation/metal/mtlcommandbuffer/present(_:) .

Common presentation `Surface::support`/`SurfaceSession::support` reports the fixed ordinary native format/mode/alpha subset and actual Vulkan image extent (Metal accepts caller pixel size). `SurfaceSupport::preferred` picks a supported configuration. `suspend` now retires native chain/drawables, so a minimized or detached app can release presentation resources without dropping the device. Vulkan tracks actual queried image extent separately from observed client dimensions for rotation/resize.

`win32_present` uses real `support().preferred(...)`, rebuilds the graph pipeline only when format changes, rebuilds the offscreen target only when image extent/format changes, suspends on minimization, exits when its own window closes, and reconfigures after Outdated/Unavailable. Native window owners are thread-bound; Apple/Android callers must perform GPU teardown on their lifecycle owner thread.

Unified owned-window entry on Windows, Android, macOS and iOS: `NativeDevice::open_window(&NativeWindow, AdapterChoice::Default)` returns device + `SurfaceSession<NativeWindowSurface>`. `gpu/examples/support/window_triangle.rs` is a reusable ordinary consumer used by `win32_present`; apps can bring it into their Rust source and call `draw` from owner-thread frame callbacks. See `gpu/WINDOW_PRESENTATION.md` for the lifecycle recipe.

`NativeDevice::execute_color_commands` submits 1–64 ordered ordinary color clears and copies in one native command buffer, permitting dependent clear→copy→partial copy or overwrite while validating full initialization and exact distinct source/destination resources. Vulkan predicts layouts and emits per-operation memory barriers; Metal records render/blit encoders in one command buffer. Failed completion conservatively invalidates modified state; uncertain submission retains owners. This is not arbitrary retained drawing/compute.

`NativeDevice::execute_buffer_commands` records dependent four-byte-aligned owned-buffer fills/copies in one native submission. Prior writes can be read/overwritten later by distinct source/destination commands. Vulkan emits transfer read/write dependency and final host/graphics visibility barriers; Metal orders tracked blit encoders within a single command buffer. Bounded 1–64 commands, no arbitrary memory access or foreign resources.

Owned buffer↔color texture transfers now use `BufferTextureLayout` and `NativeDevice::{copy_buffer_to_texture,copy_texture_to_buffer}`. Aligned and bounded pitch/offset, exact region and usage, initialization and same-device ownership are checked. Native copy avoids intermediate host staging allocations and leaves row padding untouched; no arbitrary external memory or unvalidated image format.

`NativeDevice::execute_transfer_commands` now combines the ordered buffer, color and pitched owned-buffer↔texture copy paths in one actual native command buffer. Predicted initialization/layout and buffer visibility dependencies span resource types; homogeneous APIs share the same backend implementation. A 1–64 command batch is fully preflighted before recording. No arbitrary command/foreign memory; ordinary native transfer baseline only.

Vulkan reused ordinary single-color graph targets now retain one exact pipeline/mip/extent image-view/framebuffer set on the target itself. Repeated draw to the same target skips native image-view and framebuffer creation/destruction. Cache target owns the render pass via pipeline and drops cached view/framebuffer before image, avoiding cyclic ownership or retaining a dead resized target. Depth or a single MSAA resolve now reuse the same cache when exact identities/mips match; depth and strictly-decreasing sample resolve ownership cannot create a color-target cycle. MRT retains transient path; Metal unchanged.

Vulkan graph descriptors retain a bounded four-entry immutable descriptor-set/pool cache per pipeline. Exact binding identities and uniform offsets/ranges must match, using Weak resource identities (no dead image/buffer ownership or pointer-ABA reuse). All owner/format/filter/feedback/init/layout checks still run per draw. Cache hit avoids native descriptor-pool creation, set allocation, update and destruction; current draws retain the active pool and resource owners, including quarantine path. Metal unchanged.

Opt-in read-only `NativeDevice::create_immutable_index_buffer` uploads owned native-endian u16/u32 index bytes and retains exact CPU proof plus 4KiB block bounds. Repeated indexed validation no longer reads back device-local buffer contents; partial edge blocks scan original bytes, complete interior blocks use a logarithmic min/max/sentinel segment-tree query, all format/range/restart/base-vertex/owner checks remain. Immutable public usage excludes COPY_DESTINATION and STORAGE, no writable alias is returned. This deliberately trades a retained CPU copy for avoiding per-draw index transfer; ordinary mutable-buffer validation remains unchanged. Local `graph_render --immutable-indices` covers ordinary or `--restart` device-local examples.

Vulkan synchronous command submissions now lease one idle command pool/primary command buffer per persistent device. Known-complete or never-submitted recording returns it; next submission resets it before recording, skipping repeated pool creation/allocation/destruction and fixed command lookup. Device loss destroys as before; uncertain completion removes the pool from the return path and quarantines all referenced resources. Context destroys its idle pool before device; no async reuse or cross-thread sharing.

Vulkan and Metal private image upload/readback staging now reuse one exclusive idle scratch buffer per persistent device, capacity grows geometrically from 4KiB up to 32MiB; larger transfers are uncached. Device wrapper owns cache separately from native Context, avoiding cycles. Only the cache-only Rc can be reused, active or quarantined transfers never reuse it. Each transfer initializes the exact copied rows/regions and readback exposes only completed written bytes; padding remains private. No public buffer semantics changed.

Device-local buffer single and multi-region upload/readback now share the same bounded private staging lease used for image transfers. The temporary public-wrapper representation is internal and validates only the requested span, not native cached capacity. Unaligned readback still expands native copy ranges and copies only requested bytes; user-created buffer semantics unchanged.

Repeated bounded storage-buffer map/zip dispatches use one private device-wrapper-owned host-visible 16-byte element-count uniform when exclusively idle. Its bytes are rewritten through the same checked native write path; no repeated native uniform allocation/zeroing, and quarantined device ownership still rejects reuse. It is not user-visible or aliased to storage destinations.

Vulkan persistent bounded buffer map/zip pipelines now retain up to four immutable native descriptor pool/set pairs using exact weak source/second/destination/count buffer identities and storage range. Repeated dispatch with same elements and buffers avoids pool/set allocation/update (the count uniform is reused separately). Every dispatch still validates owner and bounds and retains resources through known completion. No arbitrary compute source or layout expansion.

Repeated bounded RGBA8 image map/zip now reuse native single-mip storage image views attached to their own Vulkan texture and up to four immutable descriptor pool/set pairs per pipeline. Weak view identities avoid retaining dead textures; the texture drops its private view before image destruction. Exact same-device/format/layout/initialized-source checks still run, and ambiguous completion retains both textures/views and descriptor owners. No broader arbitrary storage-image capability.

Native owned-window `NativeDevice::draw_window_graph` directly renders a full ordinary single-color pass into an acquired drawable (same graph API, single sample, optional depth, no preserve/MRT/resolve). Win32/Android request COLOR_ATTACHMENT usage only if admitted; `NativeWindowFrame::supports_direct_render` tells caller whether to use it or the existing offscreen copy. Vulkan acquired-image alias retains its chain without owning/destroying swapchain image, transitions to PRESENT_SRC after the same render command; Apple retains the drawable texture. No extra copy or offscreen color allocation on direct path. Runtime validation of this new path pending.

Direct Vulkan window rendering now retains one framebuffer/view set per acquired swapchain image rather than in its one-frame alias. Exact pipeline/depth/mip/extent must match. Swapchain retirement releases cached framebuffers and image views before destroying the native chain; unknown completion quarantines them. No cache holds its acquired-frame alias or swapchain via a parent-reference cycle. This avoids recreating direct image views/framebuffers each frame at stable window size.

Vulkan WSI now retains one acquisition fence per chain, resetting only when its previous acquisition completion is known. Successful `present` no longer issues a redundant second queue-wide idle wait after the already-completed rendering command; the owned chain remains live, subsequent acquired images are used only after their fence, and retirement/error still establishes native queue completion. `present` confirms native queue acceptance, not actual screen scanout. References: https://docs.vulkan.org/refpages/latest/refpages/source/vkAcquireNextImageKHR.html , https://docs.vulkan.org/refpages/latest/refpages/source/vkResetFences.html , https://docs.vulkan.org/refpages/latest/refpages/source/vkQueuePresentKHR.html .

Vulkan recycled command sessions now retain one private submission-completion fence as well as their pool/primary buffer. A successful submit waits only on its exact fence, avoiding a normal queue-wide idle call. Failed submit or fence wait falls back to queue/device-idle completion proof; device loss and unknown completion preserve the previous release/quarantine rules. The CPU call remains synchronous; no resource mutation before execution completion. https://docs.vulkan.org/refpages/latest/refpages/source/vkQueueSubmit.html and https://docs.vulkan.org/refpages/latest/refpages/source/vkWaitForFences.html .

`NativeDevice::{create_indirect_draws,draw_graph_indirect}` adds actual Vulkan vkCmdDrawIndirect/vkCmdDrawIndexedIndirect and Metal fixed indirect rendering. Typed CPU-owned 1–4096 argument packets are uploaded once to private immutable native INDIRECT buffer; validated geometry, exact index bounds, ranges/materials and owner checks run before recording each batch. No arbitrary mutable/GPU-authored argument path. Same geometry/material/state across packet list. Vulkan enables actual reported multiDrawIndirect and drawIndirectFirstInstance features: multi-draw emits one native call for all ≤4096 packets, otherwise one native call per packet; nonzero firstInstance must be reported by `supports_indirect_first_instance` (Metal conservative zero-only baseline). Khronos required supported maxDrawIndirectCount ≥65,535, so no unverified device limit assumption. Metal selectors explicitly gated. Local `graph_render --indirect` covers indexed example and can combine `--restart`/`--immutable-indices`. See official https://docs.vulkan.org/refpages/latest/refpages/source/vkCmdDrawIndirect.html and https://developer.apple.com/documentation/metal/mtlrendercommandencoder/drawindexedprimitives(type:indextype:indexbuffer:indexbufferoffset:indirectbuffer:indirectbufferoffset:) .

Vulkan now enables reported fullDrawIndexUint32 and explicitly checks the conservative raw index maximum of 2^24−1 when absent. The exact scanned/immutable maximum after baseVertex is reversed to the raw index; fixed restart sentinels stay excluded. Both direct and sealed indirect draw paths share this check; no assumption that every Vulkan device supports the full u32 range. Khronos Limit Requirements: https://docs.vulkan.org/spec/latest/chapters/limits.html .

Native ordinary `draw_window_graph_batch` accepts validated geometry/material/state spans directly on an acquired drawable in one pass; `draw_window_graph_indirect` uses sealed native draw packets directly on the same drawable, and `draw_depth_graph_indirect` covers ordinary depth-only target. These reuse the exact same validation/native encoding and do not add an unvalidated path. Local `win32_present --indirect` (cargo example args after `--`) uses two non-indexed typed packets, prefers direct drawable or explicit verified offscreen fallback.

Sealed indirect packets now precompute exact nonindexed vertex/instance maxima once during creation. Each draw validates shared geometry using the aggregate monotone byte-range bound instead of repeating every vertex attribute/range check for every packet. Indexed packets still obtain actual exact per-range/base index maxima; repeated identical mutable-index ranges are proved only once within the synchronous preflight (no writes can intervene). No unvalidated packet or geometry change is admitted.

`NativeDevice::draw_graph_sequence` records 1–64 compatible ordinary single-color pipelines, each with its own validated material and geometry, inside one Vulkan render pass/command submission. Attachment is cleared once; pipeline switches follow native render-pass compatibility, read-only sampled transitions deduplicated before pass, all resources retained through completion. Initial subset one single-sample color target with optional exactly shared cleared depth or depth/stencil attachment, no MRT/resolve or indirect spans. Metal now records compatible pipeline/material/geometry switches in one native render encoder and one command buffer, resetting shared raster state between pipelines and retaining all owners. Same example runs both backends locally.

Local `cargo run -p lutinrs-gpu --example pipeline_sequence` draws two distinct ordinary material pipelines in one pass and checks both colors; this source example has not been run here.

`NativeDevice::draw_window_graph_sequence` now connects the same true compatible multi-pipeline single-color pass directly to an acquired application window image. Vulkan ends the shared render pass and transitions to PRESENT_SRC in that submission; Metal uses the retained drawable texture. No extra offscreen copy. Uses existing direct-render capability admission and frame state/retirement rules; call separate offscreen sequence/copy where color attachment is unavailable.

Compatible multi-pipeline color sequences now admit one common owned non-stencil depth attachment with identical identity/mip/clear across every pipeline. Depth clear/store happens once, each pipeline may set its own depth comparison/write state, and later draws use earlier depth contents in the same pass. Vulkan transition/cache and Metal depth attachment/state are native, feedback checks cover the shared depth, failure state and quarantine stay tracked. Local `pipeline_sequence --depth` demonstrates the shared attachment.

The same compatible multi-pipeline sequence now admits an exactly shared depth/stencil attachment when every pipeline uses stencil. Clear/store once, per-pipeline native depth/stencil state and dynamic front/back references (Metal optional selector checked), no re-clear between mask write and later test. Mixed stencil-presence pipelines remain rejected. `pipeline_sequence --stencil` local example writes a mask with the first pipeline and uses NotEqual on the second; left green survives red-overlap only when stencil is preserved across native pipeline switch.

A compatible `draw_graph_sequence` may use one common multisample color target and an identical single-sample resolve attachment on every request. The pass clears once and resolves only at the end; optional shared depth/stencil remains compatible. Run `pipeline_sequence --msaa` (optionally `--depth` or `--stencil`) locally on a supporting device. General MRT sequence/encoder remain separate work.

For offscreen compatible pipeline sequences, all plans must share the same load/clear policy. `--preserve` in `pipeline_sequence` renders a blue background in an initial pass and checks that untouched pixels survive the subsequent material sequence (`--depth` / `--stencil` also preserve their shared attachment). Direct drawable color loading remains deliberately rejected.

Offscreen `draw_graph_sequence` now accepts 1–4 shared ordered color attachments, including matching per-color MSAA resolves. All identities, levels, formats, clear values and load policy must agree before encoding. Vulkan uses a transient framebuffer for multiple color attachments rather than creating cyclic cache ownership. `dual_color --sequence` checks both pipelines in one pass (combinable with `--four` and `--msaa` on supported hardware). Native window draws remain single-color.

`NativeDevice::draw_depth_graph_sequence(depth, draws)` shares one depth-only attachment across up to 64 compatible pipelines (including alpha-cutout materials where admitted). Requests omit their depth field; the common target is supplied once. No color attachment or color blend command is encoded. `depth_only --sequence` exercises the native pass then samples the resulting depth in a separate color render.

`PipelineIndirectDraw` / `NativeDevice::draw_graph_indirect_sequence` execute sealed ordinary draw arguments across compatible color material groups in one native pass. The whole sequence is bounded to 64 groups and 4096 packets, validates geometry and ownership before recording, and uses Vulkan multi-draw when enabled or explicit native per-packet indirect calls. No arbitrary writable/GPU-generated argument buffers are exposed. `pipeline_sequence --indirect` uses two packets per material.

Indirect material sequences share the single-group aggregate geometry proof: nonindexed maximum vertex and instance bounds are precomputed from sealed packets; indexed draws still inspect every unique mutable index range within each group. This avoids repeated per-vertex layout checks without skipping validation.

Sealed indirect material groups also compose with `draw_depth_graph_indirect_sequence` (shared depth/stencil only) and `draw_window_graph_indirect_sequence` on admitted native window backends. Window calls remain full single-color clear with no MSAA resolve or MRT; only the acquired app-owned drawable is used.

Typed same-coordinate image compute additionally supports exact `Rgba16Float` and `Rgba32Float` formats via `compute_image_map_with_format` / `compute_image_zip_map_with_format`. For the same-format functions sources and destination must match the shader's format, extent and a storage descriptor. NaN output becomes zero; finite and infinite values are clamped to the destination's representable signed range (RGBA8 retains 0..1). Vulkan uses explicit SPIR-V formats 1/2/4, checked native format support; Metal separate read/write textures. `storage_image --hdr` checks signed values beyond normalized range. References: https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html, https://docs.vulkan.org/guide/latest/storage_image_and_texel_buffers.html, https://developer.apple.com/metal/Metal-Feature-Set-Tables.pdf.

`compute_image_map_convert` / `compute_image_zip_map_convert` permit distinct supported source and destination RGBA formats in the same bounded operation. For the two-format zip helper, both source images share one exact format; the output has its own explicit format and range. Vulkan declares distinct SPIR-V image types when needed and checks both native capabilities. Metal uses independent typed reads/writes. No implicit color-space conversion is introduced. `storage_image --hdr` also checks HDR to normalized RGBA8 conversion.

`dispatch_image_compute_pipeline_level` and `dispatch_image_compute_pipeline_zip_levels` select an initialized source mip and a same-extent destination mip of distinct owned storage textures. The native dispatch uses single-level views; Vulkan caches views by original level and transitions only the selected subresource, Metal retains views and tracks initialization on the original level. Legacy entry points select level 0. `storage_image --mip` checks level 1 and verifies level 0 is unchanged.

`compute_image_zip_map_formats` admits individually typed first and second source images (such as RGBA32Float color and RGBA8 mask), with a third explicit output format. Vulkan reuses matching types and emits distinct SPIR-V image types for differing formats; exact native format checks cover every image. No external shader or arbitrary memory. `storage_image --hdr` checks a mixed-format mask in addition to conversion.

Storage-image pipeline creation now deduplicates and checks the declared native Vulkan format capabilities once; exact pipeline/texture identities retain the proof on each dispatch. Metal lazily caches distinct single-level storage views on their original owner and never stores a self-alias; Vulkan retains its mip view/descriptor cache. No runtime timing is asserted without local measurements.

`NativeImageComputePass` / `execute_image_compute_passes` encode 1–64 dependent same-coordinate typed image transforms in one native command submission. All passes are preflighted before encoding, and earlier output mips can be later inputs. Vulkan simulates per-mip layouts before submission and inserts actual per-pass barriers; Metal serial tracked-resource compute encoders share one command buffer. Completion publishes writes, uncertain completion invalidates affected states and retains native owners. `storage_image --sequence` exercises two dependent maps with an initially uninitialized intermediate.

`NativeBufferComputePass` / `execute_buffer_compute_passes` execute up to 64 graph-generated ordinary vec4 map/zip passes in one native submission. The caller initializes input buffer contents; subsequent passes may read previous outputs. A distinct element count has an immutable private uniform for the whole submission, while repeated counts share it. Vulkan inserts per-pass compute/transfer/host visibility barriers; Metal serial compute encoders share the command buffer. Legacy single dispatches use the same native path.

`persistent_resources --compute-sequence` chains count-3 and count-2 vec4 maps through an owned intermediate, checking both transformed output and the untouched final element. This is a local example; no runtime validation is claimed for this code revision.

`Graph::sample_spatial_grad` accepts explicit Float3 derivatives for ordinary volume and cube sampled textures in a fragment graph. SPIR-V uses the matching spatial sampled-image type and Grad operand; Metal emits gradient3d/gradientcube. Vertex graphs reject gradient sampling as before. Cube derivatives are pre-projection 3D direction derivatives, not face-local UV. See Khronos SPIR-V and Apple's Metal Shading Language Specification; native examples remain local validation.

`spatial_graph --gradient` exercises the 3D volume and cube-direction gradient paths with tiny synthetic owned textures and retains the ordinary array/line sampling checks.

`sample_array_grad` / `sample_array_dynamic_grad` and corresponding `sample_cube_array_*_grad` add fixed or bounded view-relative layer/cube selection with explicit spatial derivatives. Gradient operands deliberately omit the array index, as required by SPIR-V `Grad` (https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html). Existing required layer metadata and clamping are preserved; a local source-level test checks layer bounds and Metal gradient kinds. `spatial_graph --gradient` also uses a bounded dynamic layer.

`Graph::fragment_attachments(colors, depth, cutout)` combines 1–4 typed MRT color outputs, optional normalized custom fragment depth, and optional scalar alpha/threshold cutout. SPIR-V emits the exact output locations, DepthReplacing when needed, and structured kill branch; Metal emits matching color and depth attachments and discard. Native validation still requires writable single-sample depth and no depth bias for custom depth. `dual_color --attachments` can combine with `--four` or `--sequence`; `--cutout` and `--depth-reject` verify discarded/rejected output.

`Graph::vertex_points_dynamic` compiles a per-vertex ordinary point sprite size with declared maximum 1..32 pixels. Nonfinite values become 1 and finite values are clamped to [1, maximum] in SPIR-V/MSL; native pipeline feature checks use the declared maximum. `point_graph --dynamic` drives point sizes from each vertex index.

`Graph::depth_output` and `NativeDevice::create_depth_output_graph_pipeline` implement a depth-only custom normalized fragment output with optional scalar alpha cutoff. The native render pass has no color attachments; the existing writable single-sample depth and no-bias guard applies. `depth_only --custom-depth` writes 0.8 rather than fixed 0.2 raster depth and checks the later comparison sample.

`gather_color_average` uses one fixed checked RGBA channel and equal-weight native four-texel gather, avoiding exposure of potentially differing gather order. Vulkan uses `OpImageGather` with a 32-bit constant component and ordinary Shader capability (no extended offsets); Metal emits ordinary 2D gather with fixed component. Fragment-only. `textured_graph --gather` checks the green channel with synthetic texture data. Reference: https://registry.khronos.org/SPIR-V/specs/unified1/SPIRV.html and Metal gather signatures recorded by https://github.com/gpuweb/gpuweb/issues/2327.

Compatible multi-color and depth-only Vulkan sequences retain one exact shared framebuffer on the device wrapper (not on a texture or native context) for repeated passes. The cache is admitted only below a 64 MiB total logical attachment bound, keys exact pipeline/texture/level/aspect/extent, and child views retain all native owners. Larger passes remain transient. This avoids reciprocal texture ownership cycles and repeated framebuffer creation; no timing claim without measurements.
First-pipeline ownership is now checked before obtaining its native render pass or creating either sequence framebuffer type.

The same bounded shared framebuffer cache now serves ordinary single-pipeline multi-color/depth-only draws and material sequences, so repeated G-buffer or shadow passes can reuse native framebuffer/views across either entry point.

`NativeDevice::trim_caches` releases wrapper-owned staging/count and bounded shared framebuffer caches and Vulkan acknowledged-idle command pools for app memory pressure. Live caller resource and per-texture/per-pipeline caches stay valid; quarantined devices return an error, never force resource release. `persistent_resources --trim` reuses existing pipeline/buffers after trim.

A retained shared framebuffer hit now compares the borrowed exact attachments directly, avoiding a heap allocation for the key vector and recomputing immutable image-size totals. Misses still enforce the logical-memory bound. No timing claim without a local benchmark.

`trim_texture_caches(texture)` selectively evicts this owned texture's internal framebuffer/storage views and a matching shared device framebuffer, without invalidating the texture or independently returned sampled views. Backend ownership is checked; no global external-resource registry is touched.

`Graph::select_components` adds lane-wise typed vector comparison/selection in vertex, fragment, bounded element-map and image-map shaders. SPIR-V vector bool comparisons feed OpSelect directly (no scalar condition replication), MSL uses vector select. It enables branchless per-channel tone-map/color thresholds, without arbitrary control flow. `storage_image --components` checks independent RGBA channel selection.

`srgb_decode_rgb` and `srgb_encode_rgb` compose the standard piecewise extended signed sRGB transfer functions using native typed vector operations, retaining out-of-range finite RGB until later explicit gamut/format policies. Alpha is untouched by design. Do not apply these helpers to already-decoded native sRGB samples or native sRGB attachments that encode on store. `storage_image --srgb` checks separate decoded values and native two-pass roundtrip from float texture. Reference: https://www.w3.org/Graphics/Color/srgb and https://www.w3.org/TR/css-color-4/.

Selective `trim_render_pipeline_caches`, `trim_compute_pipeline_caches` and `trim_image_compute_pipeline_caches` evict owned Vulkan descriptor pools and any matching shared device framebuffer without invalidating native pipelines. Metal uses direct encoder bindings, so these entries perform actual owner validation but need no descriptor eviction. Texture-owned caches can be trimmed separately.

Additional native persistent 2D sampled/renderable/transfer formats: R8/RG8/RGBA8 SNORM and R16/RG16/RGBA16 UNORM or SNORM. Byte sizes and Vulkan/Metal enum mappings are explicit; Vulkan queries exact image configuration, Metal gates Apple2/Mac2, with conservative Apple4/Mac2 for new 16-bit normalized multisample resolve. Storage-image compute's RGBA8/16F/32F subset remains unchanged. Sources: https://docs.vulkan.org/refpages/latest/refpages/source/VkFormat.html and https://developer.apple.com/metal/Metal-Feature-Set-Tables.pdf.

`normalized_target` / `normalized_target --16` draw a signed RGB triangle into actual RGBA8/RGBA16 SNORM native targets and check signed readback codes within one quantization step. Their local execution remains unverified in this revision.

RGBA8 SNORM also supports native typed storage-image map/zip and explicit format conversion. SPIR-V image format 5 is Shader-capability baseline, with exact device format admission; output clamps to [-1,1] instead of UNORM [0,1]. `storage_image --snorm` exercises signed saturation and quantization. Extended 16-bit normalized storage formats remain pending.

`compute_scalar_image_map` / `compute_scalar_image_zip_map` add actual typed R32Float storage images (SPIR-V format3 Shader baseline). Graph inputs/output are Float, reads explicitly extract only red and stores construct a native vec4 with unused components zero; no undefined missing-channel assumptions. Useful for ordinary height/mask graphics data. Vec4 map APIs reject R32Float and remain separately typed.

`storage_image --scalar` checks dependent signed scalar multiplication from two owned R32Float input images.

- Typed scalar maps can now convert or combine exact R8/R16 UNORM/SNORM, R16Float and R32Float source textures using `compute_scalar_image_map_convert` and `compute_scalar_image_zip_map_formats`. RGBA16 UNORM/SNORM is admitted by the four-channel graph. Vulkan emits StorageImageExtendedFormats only for these exact formats; native format and allocation checks still apply. Writes clamp to the destination range and reject mismatched channel counts before native work. Platform compile/runtime validation for this addition remains pending.

- `compute_vec2_image_map_convert` and `compute_vec2_image_zip_map_formats` provide exact RG8/RG16 UNORM/SNORM and RG16Float/RG32Float ordinary storage image maps (normal/UV/2-channel material fields). Reads use only XY; writes explicitly zero the unused channels. Native availability remains device-gated; newest formats not manually tested.

- Explicit `compute_image_channel_map` / `compute_image_channel_zip` accept independently typed R, RG and RGBA image inputs and output, to extract height/masks, assemble normal fields, or combine material color and opacity directly on owned textures. Each graph input and output channel type must match its own exact native format. Existing preserving APIs still require equal channel counts. No implicit missing-channel broadcast, foreign resources or arbitrary shader source. Latest platform verification remains pending.

- Packed RGB10A2 UNORM and R11G11B10 unsigned finite HDR storage maps use exact native formats (SPIR-V 11/8). The latter requires Float3 graph output/input, clamps independent red/green max 65024 and blue max 64512, and writes no alpha storage. Metal requires Apple3 or Mac2 for packed shader writes (per official Metal feature table); Vulkan checks exact device format/allocation support. New packed code remains manually unvalidated.

- `NativeDevice::copy_depth_mip` copies a complete initialized Depth16Unorm/Depth32Float mip into a distinct, equal-format and equal-extent owned single-sample texture with explicit transfer usage. No stencil, multisample resolve, aspect reinterpretation or CPU readback. Vulkan copies the depth aspect with existing tracked transitions; Metal uses native equal-format texture blit and completion tracking. Actual new platform verification pending.

- `copy_depth_mips(&[DepthCopy])` batches up to 64 independent complete depth-only mip copies in one native command submission and exact completion, with no repeated subresource in a batch. The single-copy wrapper uses the same full validation.

- Local consumers: `depth_only --copy-depth` samples and renders the copied depth rather than the initial render target; `storage_image --packed` exercises two dependent native passes through R11G11B10 and back into RGBA32Float for exactly representable RGB. These are source examples for local execution, not claims of execution on new hardware.

- `gather_color_taps` and `gather_depth_comparison_taps` return the ordinary native four base-level taps instead of forcing an equal average. Vulkan/Metal use the existing bounded 2D gather operations with no new offsets or capability. Lane order is backend-native; write order-independent reductions for portable results (e.g. min/max/mean). Fragment-only. New source is not manually validated.

- Native sampled shaped color views may apply component swizzle on descriptor-compatible arrays, volumes, cube/cube-array and 1D/2D shapes. Vulkan retains exact format feature and cube-array gates; Metal retains texture-type compatibility, Apple2/Mac2 swizzle support and selector gating (no new shape fallback, e.g. Metal 1D arrays still unsupported). View-only reinterpretation; no depth/storage/attachment or texel copy. New shape combinations need local verification.

- `copy_image_regions` now also supports a same-owned-image copy across disjoint mip/layer sets, including copying one array layer or cube face to another. Validates all source/destination subresource sets before encoding; any intersection across the batch or repeated subresource is rejected. Native Vulkan transitions and Metal texture blits retain disjoint layouts/regions; no overlap, same-mip/layer copies or dependency cycles. No new platform runtime verification.

- Ordinary 2D `copy_texture`, `copy_textures` and ordered color/heterogeneous native transfer commands admit same-owned-texture copies between distinct mip subresources. The independent batch still forbids all repeated subresources; ordered commands track each mip independently and may consume earlier full writes. Same-mip copies are rejected even when rectangles do not overlap. Native Vulkan tracks distinct layouts; Metal blit uses distinct levels. New code remains unvalidated on platform hardware.

- `copy_texture_to_image` / `copy_image_to_texture` perform direct GPU transfer of a complete ordinary 2D color mip into/from an exact-format array layer or cube face, including rendered reflection-map faces and material array layers. Bounded single-sample equal extents, exact format mapping, explicit source/destination transfer usage, distinct owners, initialized source; no CPU staging or image capture. Vulkan independent native layout transitions and Metal texture blit. Source-only newest implementation; platform validation pending.

- `copy_texture_image_batch(&[TextureImageCopy])` combines 1–64 independent direct GPU copies in either direction in one native submission (e.g. six independently rendered cube faces). No texture mip or image subresource repeats across the batch, so no unresolved dependency or overlap. All resource and initialization checks precede recording. Single-transfer APIs delegate to it. No manual platform test.

- `create_texture_view_swizzle` adds direct sample-only component mapping for ordinary 2D render/texture targets, with view metadata and selected mip range. Same exact format, single-sample sampled color only; depth/MSAA/storage/attachments retain identity views. Native Vulkan component mapping and Apple2/Mac2 selector-gated Metal swizzle, no copy. New source platform verification pending.

- Signed vertex/instance stream attributes `Sint32`, `Sint32x2/x3/x4`, `Sint8x4`, `Sint16x4` with explicit `Graph::vertex_sint_input_as_float` conversion (SPIR-V OpConvertSToF, MSL int/intN conversion). Render plan rejects signed/unsigned/normalized mismatches, integer attributes remain vertex-only, and float32 conversion may round values beyond exact integer representability. No new cloud functional test.

- Vertex formats now also admit Uint32x3 and packed signed/unsigned/normalized 8/16-bit two-component attributes (e.g. quantized UV/normal fields), using matching native vector types and 2/4-byte sizes; existing conservative 4-byte offset/stride alignment remains. Metal Sint16x4 uses native Short4 (18), not previous Char4Normalized (12). No manual test.

- Three-component packed 8/16-bit unsigned, signed and normalized vertex streams plus `Float16x3` now map to native Vec3 inputs, with exact 3/6-byte format size and the existing conservative offset/stride alignment contract (padded streams). This covers quantized position/normal/color triples without forcing Vec4 data. No manual test.

- `compute_typed_map` / `compute_typed_zip_map` extend ordinary owned same-coordinate buffer compute from Float4 to native Float/Float2/Float3 streams, preserving graph element type. Native storage array strides 4/8/16/16 bytes (Float3 has unspecified padding), exact descriptor range checks and logical count guards, existing ordered passes, no external bindings/addresses. Vulkan SPIR-V typed array and Metal typed pointer. New source, no manual platform test.

- `compute_stream_map` / `compute_stream_zip` explicitly convert or combine independent scalar/vector buffer stream element types at matching invocation index (e.g. compose UV+height into position vectors). Each binding has its own native stride, exact range check and descriptor-cache key; mixed-type maps must use distinct output buffer, zip outputs always distinct. Existing preserving APIs unchanged. No arbitrary indexing or external bindings. New source only, platform verification pending.

- `execute_buffer_compute_slice_passes` uses bounded app-owned storage subranges, aligned to the conservative 256-byte portable storage descriptor offset (`COMPUTE_STORAGE_ALIGNMENT`; Vulkan core limit and Metal native data alignment). Exact independent count/stride/offset range validation and descriptor cache keys; same buffer disjoint spans allowed, same-span in-place only for identical one-source element type, all other output overlap rejected. Vulkan barrier covers written range; Metal binds native offsets. Up to 64 ordered passes, no raw memory addresses or arbitrary indexing. No manual platform test.

- `copy_texture_image_regions` supports direct GPU subrectangle copies between a 2D render/texture mip and an exact-format array/cube face. Each side has its own checked origin and extent, matching one-layer rectangle, partial destination must already be initialized (preserves untouched texels), one unique subresource per independent batch. Native Vulkan region offsets and Metal source/destination origins; full APIs delegate. New code untested manually.

- `execute_image_compute_regions` restricts ordered same-coordinate typed image dispatches to checked rectangles. Full existing APIs use rectangle of entire mip; partial output must have initialized surrounding contents. One immutable internal uint4 bounds uniform per distinct rectangle, native Vulkan descriptors and SPIR-V guards plus Metal dispatch-local guards. No arbitrary coordinates or cross-texel access. Source-only new path; platform validation pending.

- Local consumer flags `storage_image --rect` (only 3×4 rectangle modifies initialized 9×7 destination) and `persistent_resources --stream-slice` (one owned arena, disjoint scalar+UV inputs into Float4 output). Both exercise public newest APIs with exact expected data, supplied for local execution; not executed manually in cloud.

- `execute_image_compute_mapped_regions` explicitly maps equal-size local rectangles between independently offset, possibly differently sized owned source/second/destination mips. Each origin and rectangle is checked separately; optional second origin must match actual source count. Native shader derives fixed local coordinates for each binding and checks actual size; still no arbitrary indexing, resampling or aliasing. Internal 32-byte immutable bounds uniform and exact descriptor range, partial destination must already be initialized. Legacy whole/rect APIs retain prior equal-mip-extent contract. No manual testing.

- Mapped image dispatches also admit distinct mips of the same owned texture, with independently retained native storage views and per-mip tracked layouts. All source/destination mip subresources must still differ; even nonoverlapping rectangles in the same mip are rejected. This permits multilevel material/atlas transforms without an extra allocation or host transfer. No manual validation of the new path.

- Graph draws now permit sampling an initialized view of other mips of the same owned render/resolve/depth texture, only when its entire view range excludes every attached mip. This enables programmable mip rendering without a separate intermediate texture. Both public validation and Vulkan/Metal backend feedback checks use the exact mip range; same-mip feedback and duplicate attachment textures remain rejected. Actual platform validation pending.

- `TextureDescriptor::with_srgb_views` and `create_texture_view_format` enable same-byte linear/sRGB paired RGBA8/BGRA8 interpretations on ordinary sampled transfer-only 2D textures. Opt-in Vulkan mutable-format allocation and exact sampled-view feature checks; Metal explicit compatible pixel-format view, with optional swizzle. Storage/attachment/MSAA/depth or unrelated formats are rejected. Native view format metadata participates in graph binding validation and filtering checks. No new platform testing.

- Native `ImageShape::D2` layers now admit sampled/transfer single-sample depth16/depth32 resources, no stencil/storage/attachment/host byte transfer or mip generation. `copy_depth_texture_to_image` and reverse move exact complete rendered depth mips to/from one selected array layer directly in native GPU memory. A sampled `ViewDimension::D2` depth view of a selected layer can bind to the existing typed DepthTexture2d graph. Full depth-array dynamic shader binding remains pending. Platform validation pending, no manual test.

- `depth_texture2d_array` binds sampled 2D depth array views and supports fixed or finite-clamped dynamic layer comparison/raw sampling (`sample_depth_array_compare[_dynamic]`, `sample_depth_array_value[_dynamic]`) with implicit or explicit base LOD, fragment-only. The declared minimum layer count participates in graph resource validation; native SPIR-V depth array image types and MSL depth2d_array sampler selectors. No stencil, feedback, or unbounded indexing. Platform validation pending, no manual tests.

- Depth-array view-relative `texture_extent_depth_array` / `texture_levels_depth_array` and `fetch_depth_array[_dynamic]` complete bounded unfiltered depth queries, including width/height/layer count, checked fixed or finite-clamped dynamic texel/layer coordinates and declared view extents/minimum mips. Vulkan exact typed query/fetch plus scalar depth extraction, Metal depth-array dimension/read selectors. No manual testing.

- `gather_depth_array_taps[_dynamic]` supplies four native comparison taps from a bounded selected layer of a depth-array view for portable symmetric reductions, with fixed or finite-clamped layer selection. Base level, fragment-only; native lane order not promised portable. Vulkan OpImageDrefGather and MSL gather_compare; no extended offsets or arbitrary access. New source without manual validation.

- `copy_depth_texture_image_batch` batches 1–64 independent complete exact depth mip ↔ array-layer transfers in one native submission. The single-depth transfer APIs share this validation. No repeated subresource, partial depth write, CPU staging, stencil or aliasing. No manual test.

- Local `depth_array` consumer uses two cleared exact depth32 maps, one native batched copy to 2D array, then samples each bounded dynamic layer through the typed graph and checks color. Supplied for local platform validation; not manually executed.

- Native sampled depth cube and cube-array shapes (Depth16/Depth32, one sample) can receive rendered depth faces via the existing depth transfer batch. Typed `depth_cube` / `depth_cube_array` with raw and comparison direction sampling, fixed or bounded dynamic cube selection, implicit/base LOD fragment path. Six faces per cube participate in exact view/layer checks; Vulkan depth cube types and cube-array feature gate, Metal depthcube/depthcube_array selectors. New path not manually tested.

- Depth cube/depth cube-array view-relative dimension and mip-count queries now expose native width/height (and cube count, not face count, for cube arrays), checked constant mip bounds on the view. Existing native query instructions and Metal depth texture properties, no manual tests.

- Shaped `copy_image_regions` admits exact depth16/depth32 full-mip/layer/face copies directly between depth arrays/cubes (including disjoint layers in one owned image), reusing bounded native batches. Depth requires full subresources, no partial copy, stencil, CPU bytes or overlap; Vulkan depth aspect and Metal native blit. No manual validation.

- Shaped depth16/32 array/cube descriptors now opt into actual depth attachment usage; `clear_depth_image_layers` initializes up to 64 distinct selected mip/layers with native depth-only attachment clear passes in one submission, rather than intermediate 2D textures. Vulkan depth view/framebuffer/layout and Metal depth attachment level/slice. No stencil/host bytes or general direct shaped geometry draw yet. Source-only validation pending.

- Uncompressed exact-format 2D arrays/cube images may now explicitly use `ImageUsage::COLOR_ATTACHMENT`. `clear_color_image_layers` directly clears up to 64 distinct selected native attachment mips/layers/faces, one submission, Vulkan color-only renderpass/framebuffer/layout and Metal level/slice color attachment clear. Compressed/volume/1D/storage/MSAA shaped attachments still excluded; arbitrary shaped draw pending. New source no manual verification.

- `draw_graph_image_layer` and `draw_depth_graph_image_layer` render ordinary typed geometry directly to one selected owned array/cube mip/layer, no intermediate blit or CPU copy. Private one-subresource attachment adapters retain the parent, Vulkan maps view/barrier/layout to exact real subresource, Metal uses native 2D attachment view. Color single-sample/single color with optional regular depth; depth-only no stencil. Own-parent sampling is conservatively rejected across all material spans. New direct platform path not manually tested.

- Direct shaped layer render now also accepts compatible multi-pipeline direct or sealed indirect sequences via `draw_graph_image_layer_sequence`, `draw_depth_image_layer_sequence`, `draw_graph_image_layer_indirect_sequence`, `draw_depth_image_layer_indirect_sequence`. One selected attachment and one native shared pass, existing per-material layout/geometry/initialized-load checks, own-parent feedback rejection, no arbitrary GPU-produced indirect packets. No platform test.

- `depth_array --direct` local consumer renders two custom depth values directly into selected depth-array layers through the new native shaped draw adapters, then dynamically samples the array. No intermediate texture/blit in this mode; expected visible bytes still 51/204. Supplied for local run, not executed in cloud.

- `draw_graph_shaped_targets` binds 1–4 explicit shaped color mip/layer/face attachments and optional shaped depth (or ordinary 2D depth in the request), using real independent native views and existing compatible MRT pipeline validation. Single sample, no resolves, duplicate actual subresources rejected even if proxies differ, conservative reject sampling any attached parent. No staging/intermediate copy. New native path awaiting local verification.

- Native shaped 2D array/cube single-sample exact typed color images now opt into STORAGE. `execute_shaped_image_compute_passes` directly processes a selected layer/face mip on Vulkan/Metal without a temporary allocation or copy, with ordinary typed image formats, whole or checked mapped rectangles, and up to 64 ordered dependent passes. The private selected-subresource adapters are shared within the sequence, preserve parent layouts and initialization, and reject same-subresource alias within a pass. Depth/compressed/1D/volume storage remain excluded; packed Metal writes keep Apple3/Mac2 gate. No new manual tests.

Selected shaped layer draws may sample separately initialized views of the same image only when the entire sampled view excludes every attached mip/layer. A cube view covering the written face remains rejected; use an exact nonoverlapping layer/mip view. Vulkan checks the actual native attachment aliases independently; Metal receives the validated native views. Local native validation pending.

`NativeImageComputeTarget::{Texture,Shaped}` + `NativeMixedImageComputePass` permit direct native 2D mip to/from array/cube layer transforms and typed two-input combinations in the same bounded ordered submission, with optional independent rectangle origins. Whole-image extents match; exact storage formats, ownership, initialization and no overlapping bound mip/layer are still checked. Advanced 3D storage and asynchronous encoding remain pending; local validation pending.

`draw_graph_mixed_targets` accepts one to four ordinary `MixedColorTarget::Texture` or `::Shaped` targets, with optional ordinary/shaped depth in the same native single-sample MRT pass. Selected layer feedback/duplicate checks and usual resource/pipeline validation remain. MSAA/resolve and arbitrary encoder still pending for mixed attachments. Local validation pending.

Local consumer: `cargo run -p lutinrs-gpu --example storage_image -- --array` uploads one small generated RGBA8 image, submits 3 ordered native mixed storage transforms (2D→array layer0→layer1→2D), and compares both output readbacks. Not run in current cloud stage.

`draw_graph_mixed_target_sequence` shares a fixed selection of 1–4 ordinary/shaped color attachments and optional ordinary/shaped depth among 1–64 compatible material/geometry pipelines in one native render pass. It validates every material's sampled subresources and native pipeline load policies before submission. Still no shaped MSAA; local validation pending.

`draw_graph_mixed_target_indirect_sequence` similarly batches validated immutable native indirect material commands across mixed regular/shaped MRT. Bounded to 64 material groups and existing 4096 total packet limit. No arbitrary GPU-generated argument buffers are enabled; local validation pending.

`DepthTextureImageRegionCopy`/`copy_depth_texture_image_regions` extend exact pure depth16/32 native 2D↔array/cube transfers to independent rectangles, 1–64 commands in a submission, initialized partial destinations and distinct subresources only; no CPU depth byte transfer or combined depth/stencil. Native Vulkan vkCmdCopyImage and Metal texture blit region paths reused. Local validation pending.
Shaped-to-shaped exact depth copies now admit matching partial rectangles as well, with identical initialized partial-destination and disjoint same-image subresource rules.
`DepthRegionCopy`/`copy_depth_regions` applies the same pure depth rectangle copy and independent subresource constraints to two regular native textures. No CPU depth bytes or multisample/combined-depth-stencil copy is added.

`generate_depth_texture_mips(texture, DepthMipReduction::{Minimum,Maximum})` provides programmable native pure depth16/32 mip reduction through one normal full-screen depth-output pass per mip, sampling the separately initialized previous view. Even bins consume 2×2 texels; odd trailing bins include the last source pixel rather than dropping it, with 1-sized axes handled separately. The depth convention is explicit; no host pixel reads, no linear depth averaging. Per-level pipeline creation and separate submissions are the initial baseline; native local verification and reuse optimization pending.
`generate_depth_image_layer_mips` builds the same native min/max hierarchy directly in selected pure-depth array layers or cube faces. Each mip's graph pipeline is reused across all selected faces; prior level view excludes new attachment, every selected base initialized, bounded to 1–256 layer/mip draws. Faces are independent, not a seam-aware filtering operation. Local native validation pending.

`ColorMipReduction::{Minimum,Maximum,Average}` and `reduce_color_texture_mips` / `reduce_color_image_layer_mips` provide actual graph-rendered programmable component-wise color mip reduction for regular native 2D or selected array/cube layers. Odd final bins include all trailing pixels; average weights count valid taps only (not duplicated edge taps). Uses shader-visible normalized/float or decoded sRGB color, then ordinary native target format conversion. No implicit normal-vector renormalization, cube-seam filtering or compressed attachment support. Per-level submissions and native validation pending locally.

`ColorMipReduction::{NormalMapRgb,NormalMapRg}` adds native weighted normal-vector mip filtering. Linear UNORM RGB encodes [-1,1] in RGB; RG encodes XY and reconstructs positive Z before averaging. Each valid tap contributes once; normalize the averaged vector with a finite +Z fallback for cancellation, preserve averaged RGB-map alpha, re-encode. Formats are explicitly linear and matching channel layout; no sRGB normal reinterpretation or compressed storage. Local validation pending.

Local example `cargo run -p lutinrs-gpu --example mip_chain -- --reduction` exercises odd 5×3 native min/max/average with distinct expected first and final mip pixels, plus opposing RGB normal vectors and the +Z fallback. Not run in this cloud stage.

`ColorFilterKernel` + `NativeDevice::filter_color_texture` supplies ordinary bounded separable native color convolution with odd 1–15 caller coefficients (finite, explicit normalization), horizontal/vertical axis, clamp-edge integer texel reads, initialized source and distinct same-extent renderable destination mip. It uses Vulkan/Metal typed shader graph and native attachments, not CPU pixel access; normalized/float/sRGB output conversion follows usual native color writes. Local validation pending.

Retained `NativeColorFilter` (`create_color_filter`) + `filter_color_mip` allows repeated native passes without pipeline recompilation. Either side may be ordinary 2D or selected array/cube color mip; shaped compressed sampled input can use the native sampled view when device-supported, output must be admitted native renderable color. All source/target extent, usage, exact target format and feedback rules retained. Local validation pending.

`ColorMatrixKernel`/`create_color_matrix_filter` extends the retained ordinary native filter to nonseparable odd 1..7 by 1..7 row-major bounded finite color convolutions (up to 49 taps). Uses the same clamp-edge view/target path for regular or shaped images; caller controls normalization. No unrestricted shader code. Local native validation pending.

`create_color_resampler` returns a retained native color pipeline with separately specified bounded source/target extents, reused through `filter_color_mip` for ordinary/shaped resources. Nearest, bilinear, and separable 4×4 Catmull-Rom use pixel-center coordinates and clamped integer texel reads; bicubic overshoot follows ordinary destination conversion. No host image transfer. Local native validation pending.

Local consumer: `cargo run -p lutinrs-gpu --example mip_chain -- --filter` exercises native 3x3 impulse box convolution and retained nearest/linear/Catmull-Rom resampling from 3x3 to 6x6, validating generated ordinary color pixels. Not run in this cloud stage.

`query_texture_configuration`/`query_image_configuration` use the exact same Vulkan descriptor-to-image configuration code and `vkGetPhysicalDeviceImageFormatProperties` check as actual allocation, without allocating GPU memory. Reported limits include max extent/mips/layers/sample mask/resource size; `Unsupported` is returned for the exact unsupported descriptor. No claim about available memory or successful future creation. Metal returns explicit `Unconfirmed` because there is no equivalent nonallocating exact combination query; native creation remains the validation path. Local runtime validation pending.

`query_texture_format_features`/`query_image_format_features` query the selected Vulkan adapter's exact mapped format's optimal-tiling sampled/linear/storage/color/blend/depth/blit bits, including admitted compressed formats. These are native advertised bits, not a promise that a format/sample/shape/usage combination or extended shader capability is enabled. Transfer availability is checked through the descriptor query instead of interpreting Vulkan 1.0 implicit flags. Metal returns `None` explicitly; no fake per-format feature report. See Khronos VkFormatFeatureFlagBits and VkImageFormatProperties. Local native validation pending.

`ColorResolveTarget`/`MsaaColorTarget` with `draw_graph_multisample_targets` renders up to 4 ordinary multisampled color attachments and resolves directly into native single-sample ordinary or selected array/cube face views. Existing native format/sample/extent/resolve validation, distinct/feedback checks and optional ordinary MSAA depth remain. No shaped multisample allocation, implicit copy or host pixel access. Native local validation pending.

`draw_graph_multisample_target_sequence` and `draw_graph_multisample_target_indirect_sequence` share the same ordinary MSAA color/selected native single-sample resolve pairs across 1–64 compatible pipelines (including existing sealed 4096-packet bounds), with optional common regular MSAA depth. One native pass, no intermediate resolve copy. Local validation pending.

Combined depth24/stencil8 and depth32float/stencil8 native 2D arrays now admit one mip, single sample and attachment-only usage. `ShapedDepthStencilTarget`, `draw_depth_stencil_image_layer`, `clear_depth_stencil_image_layers`, and `MixedDepthTarget::ShapedStencil` use selected native combined attachment views with explicit stencil clear, no sampled/public view or copy/host access. Vulkan exact format/config and combined aspect barriers retain existing ordinary behavior; Metal D24 support gate retained, platform validation pending.

Vulkan shaped native baseline now admits one-mip multisampled 2D array attachment-only color or pure depth (no sample/copy/storage/public view). `LayeredMsaaSource`, `LayeredMsaaColorTarget`, `draw_graph_layered_multisample_targets` connect selected actual native array color/depth source layers and selected ordinary or array/cube single-sample resolves. Metal explicitly rejects shaped multisample allocation because Apple's documented texture-view type cast table does not list multisample-array→2D views; direct native slice rendering remains pending. Local runtime validation pending.

`draw_graph_layered_multisample_sequence` and `draw_graph_layered_multisample_indirect_sequence` share actual selected Vulkan multisampled array color/depth targets and ordinary/shaped resolves across compatible pipeline/material groups in one native pass; all source/resolve/attachment subresources are checked independently, existing indirect packet limits retained. Metal shaped MSAA remains explicitly unsupported. Local validation pending.
Existing selected shaped color/depth clear passes now use actual multisample descriptor sample count rather than a single-sample render pass.

Selected native combined depth/stencil layers also support compatible shared depth-only material pipeline and sealed indirect group sequences with explicit stencil clear (`draw_depth_stencil_image_layer_sequence`, `draw_depth_stencil_image_layer_indirect_sequence`), ordinary native pipeline validation and no intermediate attachment. Local validation pending.

`NativeTexturePool` + `acquire_pooled_texture` / `recycle_pooled_texture`: explicit bounded reuse of owned native 2D GPU textures, exact descriptor and actual device identity, no allocation on matching cache hit; only exclusive no-view/clone return admitted. Logical initialized contents discarded (Vulkan oldLayout UNDEFINED on next use, Metal initialization mask reset), not secure byte zero. Normal full initialization required before reading/loading, arbitrary/shared/foreign handles not reused. LRU-like oldest-return eviction (1–128 entries, ≤512 MiB logical bytes, not actual native size). No asynchronous submission changes; local native validation pending.

`NativeImagePool` extends explicit exclusive native reuse to exact shaped descriptors. Cached layer/mip metadata and Vulkan layouts/Metal initialization are discarded logically, all caller views and clone/native owners must have been dropped, no secure byte zero or implicit sampling allowed. Same bounded logical byte/entry policy and actual device identity check; local native validation pending.

`NativeBufferPool` + `acquire_pooled_buffer` / `recycle_pooled_buffer` explicitly reuse exact descriptor and placement owned mutable native graphics buffers. Outstanding clones and immutable index storage prevent recycling. Host-visible buffers are zeroed over the checked owned mapped range; device-local buffers use existing ordered native zero fill before reuse, maintaining fresh creation semantics (not a secure-erasure guarantee). 1–128 entries and ≤512 MiB described bytes, native owner isolation. Local validation pending.

`NativeBufferArena` creates one actual app-owned native graphics buffer and provides aligned free-span suballocation via exact arena/ticket tokens. 4–4096 power-of-two alignment, bounded 4096 live spans, neighbor coalescing on return, checked slice read/write and stale/foreign/released token rejection. `allocate` is metadata-only (overwriting recycled bytes required); `allocate_zeroed_arena_slice` uses ordinary native range fill. Buffer owner/placement validation retained. Slice range metadata is not an isolation guarantee for callers who separately create larger bindings against the whole app-owned arena buffer. Local validation pending.

`write_arena_slices`, `read_arena_slices`, `fill_arena_slices`, `copy_arena_slices` validate every live token and relative range before the existing bounded native batch path (1–4096 regions). Ordinary `copy_buffer_batch` now admits same-owned-buffer batches only when the complete source interval set is disjoint from every destination and destinations do not overlap, not just each corresponding pair. Actual Vulkan/Metal native copy commands; no arbitrary address or overlapping memmove. Local validation pending.
Metal batch additionally conservatively rejects corresponding adjacent source/destination spans per the documented strict same-buffer offset-distance requirement; Vulkan disjoint adjacent spans remain admitted.

`grow_buffer_arena` grows an exclusive mutable transfer-capable native arena without changing live tokens or offsets. A larger zero-initialized native buffer is allocated and only live spans are copied in one bounded native batch, then the free tail is coalesced. Existing external buffer clones reject replacement; source remains unchanged on allocation/copy failure. No CPU readback or hidden defragmentation. Local validation pending.

`Graph::uniform_padded_array<T>` with fixed and bounded dynamic loads supports native uniform scalar/vec2/vec3/vec4 arrays (1–1024 elements). The real existing native vec4 palette slots remain 16 bytes; typed extraction exposes only requested lanes. `UniformPaddedArray::data`/`binding_kind` integrates tightly supplied CPU values and exact zeroed padding into existing uniform packer/arena preserving f32 bits. No new unbounded array lowering or ABI guess. Local validation pending.

`uniform_mat2` / `uniform_mat2_array` (1–512 matrices) and fixed/bounded dynamic transforms use native padded 16-byte column slots and ordinary typed graph operations, column-major, no hidden transpose. Matrix index is clamped before doubling column indices (NaN→0), preventing cross-matrix column pairing. `UniformMat2::data` / `UniformMat2Array::data` pack exact CPU 2x2 values with zeroed 16-byte columns via existing uniform arena. Local validation pending.

Dynamic typed expression-column matrix transforms (2x2/3x3/4x4), 3x3 transpose/determinant and explicit fallback inverse/inverse-transpose transforms are available through `transform_columns*` / `inverse*_transform_columns3`. Both native shader backends reuse ordinary vector operations, check caller epsilon, avoid zero division in inactive branch and choose fallback for nonfinite or near-singular determinants. No implicit normal normalization or unbounded matrix graph. Local validation pending.

Quaternion graph math in ordinary xyzw convention: native typed Hamilton multiply, unit-vector rotation, explicit finite positive-epsilon normalization fallback, and shortest-path normalized SLERP with clamped/NaN-safe interpolation factor and near-angle linear fallback. Uses existing SPIR-V/MSL scalar/vector operations; no external animation dependency or implicit coordinate-system changes. Local validation pending.

Dynamic column-expression 4x4 transpose/determinant, inverse and inverse-transpose transforms now use ordinary typed graph cofactors and scalar safe denominator, with explicit fallback for nonfinite or near-singular determinant. Fixed 4x4 size no variable loops at shader runtime; native SPIR-V/MSL reuse existing vector operations. Local validation pending.

Native dual-source blend baseline: `Graph::fragment_dual_source(primary,secondary)` emits two inputs at the same single native color location (SPIR-V Index0/1, MSL color(0),index(i)). `BlendFactor::{Src1Color,OneMinusSrc1Color,Src1Alpha,OneMinusSrc1Alpha}` and ordinary RGB source-alpha saturation supported; dual-source shader and state must agree, one single-sample attachment only. Vulkan enables precisely reported `dualSrcBlend` at ABI feature slot 7 and rejects unsupported devices; Metal gated to Apple2/Mac2. No emulated MRT. Native runtime validation pending locally. References: Khronos framebuffer dual-source blending and Apple MSL dual-source color index semantics.
`supports_dual_source_blend` provides the selected backend's admitted capability check before choosing a pipeline.

Vulkan fixed-function native `LogicOperation` (16 standard framebuffer logic ops) via `create_graph_pipeline_logic` and `supports_logic_operation`. Enabled only when the selected physical device reports `logicOp`; restricted to ordinary single-sample linear UNORM attachments without blending/dual-source. Uses actual native color blend state logicOp, not a shader emulation. Metal explicitly unsupported. Local native validation pending. See Khronos VkLogicOp.

`DepthRasterOptions`/`DepthRasterSupport` and `create_graph_pipeline_depth_options` expose Vulkan native optional depth clamp, depth-bounds test and depth-bias clamp with explicit finite normalized bounds, required depth attachment/bias and exact reported feature gates (VkPhysicalDeviceFeatures ABI slots 11/12/14). Native raster/depth pipeline fields connected; Metal reports no supported optional controls in this baseline and rejects nondefault options instead of emulating. Local native validation pending.

Metal now wires native signed bias clamp through its existing setDepthBias:slopeScale:clamp: selector and guarded clip/clamp mode via setDepthClipMode: (conservative Apple7/Mac2 admission and selector check, reset per material pipeline). Bias clamp requires triangle depth-bias state; depth bounds still explicitly unsupported in Metal baseline pending newer-family native validation. Reference: Apple MTLRenderCommandEncoder depth bias and clip mode docs. Local runtime validation pending.

`supports_depth_resolve`/`resolve_depth_textures` implement actual native Metal pure depth16/32 multisample resolution for already initialized ordinary depth attachments (1–64 independent pairs) into equal extent/format single-sample depth mip. Uses native load+store-and-resolve with explicit SampleZero/Minimum/Maximum filter, preserving source samples, Apple3/Mac2 and selector gates. Baseline Vulkan explicitly unsupported (no depth-resolve render-pass version/extension connected); no host depth bytes or stencil. Local native runtime validation pending.

`resolve_depth_targets` connects native Metal pure-depth MSAA resolve destination to selected native single-sample array/cube face views or regular mips without an intermediate copy. Actual shape initialization updated; duplicate destinations and combined depth/stencil rejected. Vulkan depth resolve and Metal shaped MSAA source remain explicitly pending. Local runtime validation pending.

`clear_color_attachments` is an actual ordinary native clear-only render pass for 1–64 one-sample or multisample regular color attachments (no COPY_DESTINATION usage and no shader). Vulkan uses actual sample-count render pass/managed views/layout; Metal existing native load-clear/store path. Initialized color contents can subsequently be loaded/used as attachment. Local validation pending.

`NativeColorResolve`/`resolve_color_attachments` provide native color render-pass-only MSAA resolve of already initialized owned attachments (1–64 independent pairs), preserving source samples. Vulkan load/store source and resolve attachment subpass final resolve over full render area; Metal load+store-and-resolve gate Apple3/Mac2. Selected actual shaped source/destination via native proxies where backend admits them, precise owner/format/sample/extent/feedback duplicate checks, no shader, staging or transfer usage. Local validation pending.

`GraphPipelineOptions`/`create_graph_pipeline_with_options` combines existing validated polygon/restart/depth controls/logic operation and explicit multisample color retention. `create_graph_pipeline_retained_msaa` guarantees stored MSAA source in addition to resolved color (Metal native StoreAndMultisampleResolve on admitted family; Vulkan existing STORE). Shared material pipeline sequences require matching retention policy. This permits later native resolve-only passes without rerendering. Local validation pending.

`create_depth_multisample_graph_pipeline` connects actual opaque depth-only native pipeline 2/4/8 samples, pure depth16/32 and no color attachment/resolution requirement, with optional depth raster controls. Existing native depth target sample/format checks retained; regular owned depth or Vulkan admitted selected array MSAA depth layer can store samples for subsequent use. Custom-depth/cutout MSAA and combined stencil MSAA remain explicitly outside this initial path. Local validation pending.

Native graph `multisample_color_texture2d` / `multisample_depth_texture2d` bindings with declared 2/4/8 sample count and bounded per-sample `fetch_color_ms2d_dynamic` / `fetch_depth_ms2d_dynamic`: actual Vulkan multisampled image type and OpImageFetch Sample operand, Metal multisample texture read at exact sample index, no sampler, mip 0 only, native binding verifies sample count/extent/usage/aspect and excludes attached subresource. Regular app-owned 2D sampled multisample textures only; no shaped multisample sampled views or arbitrary memory. Local runtime validation pending.

- `NativeDevice::resolve_depth_texture_programmable`: same-extent pure D16/D32F sampled MSAA 2/4/8 source to single-sample depth target, explicit sample-zero/min/max via per-sample native graph reads and depth-output draw. This is separate from Metal fixed-function resolve; needs native driver/shader validation, no stencil or layered sampled MSAA source.

- `NativeDevice::resolve_color_texture_programmable`: same-extent, exact-format shader-visible color sample-zero/min/max/average from sampled regular MSAA 2/4/8 into single sample attachment. Explicit bounded native draw; real driver validation remains local. No fixed-function resolve fallback, no layered sampled MSAA source.

- `resolve_depth_image_layer_programmable` / `resolve_color_image_layer_programmable` add native selected shaped single-sample attachment destinations through the existing selected-layer owner/proxy path; ordinary regular MSAA source only. Target initialization invalidated conservatively on failure, no intermediate host readback.

- `Graph::texture_extent_color_ms2d` / `texture_extent_depth_ms2d`: native MSAA two-dimensional extent query without mip operand (SPIR-V OpImageQuerySize; MSL get_width/get_height). Sample count is explicit in typed resource declarations. No MSAA mip chain or driver guarantee.

- `Graph::fetch_color_ms2d_indexed` / `fetch_depth_ms2d_indexed`: bounded dynamic sample index driven by the typed texture count, same ordinary owned source restrictions as fixed-sample reads. NaN/inf/negative behavior follows existing bounded graph index contract; no unbounded sampling or arbitrary shader code.

- `NativeProgrammableResolve`, `create_depth_resolve_program`, `create_color_resolve_program`, `resolve_with_program`: retained native shader pipeline for repeated full-extent per-sample resolve. Exact format/sample count/extent and native graph ownership validated for each call. Convenience one-shot resolve methods delegate; keep a program for recurring use instead of recompiling each frame.

- Vulkan native shaped MSAA images with attachment + optional sampled usage admit exact 2D identity views of a single layer/mip. Existing typed regular MSAA graph bindings may read the selected shaped view with exact sample count and initialization checks. Full array views and Metal shaped-MSAA remain unsupported; no copies/storage or combined depth/stencil sampling.

- `resolve_image_view_with_program`, `resolve_image_layer_with_program`, `resolve_image_view_to_layer_with_program`: retained per-sample programs directly combine ordinary or Vulkan sampled selected-layer MSAA source with ordinary or selected native single-sample destinations. No CPU readback or implicit cross-layer access. Native execution unverified locally; Metal shaped multisample source remains unsupported.

- Vulkan native sampled multisample 2D array views, typed `ColorTexture2dMsArray` / `DepthTexture2dMsArray` and bounded `fetch_color_ms2d_array` / `fetch_depth_ms2d_array`. X/Y/layer/sample bounds checked against actual descriptor and initialized view; native array-layer sample fetch without intermediate copy. Metal MSAA-array native creation/pipeline remains explicitly unsupported (MSL lowering expressed but not native-validated). No array mip chains or stencil/storage access. Reference: Apple Metal Shading Language Specification (texture types/read), Khronos SPIR-V OpTypeImage/OpImageFetch.

- Native sampled array graph extent query (`texture_extent_color_ms2d_array` / depth variant) and ordinary single-sample color 2D-array gather (`gather_color_array_taps`, `_dynamic`). Native gather lane ordering is backend-specific; fixed/bounded layers validated. MSAA array remains Vulkan-only native.

- `GraphPipelineOptions::sample_mask` and `NativeDevice::supports_sample_mask`: Vulkan native static raster sample-mask for 2/4/8 samples (only bits 0..count-1); zero intentionally covers none, None preserves default coverage. Actual VkPipelineMultisampleStateCreateInfo pSampleMask (one live word, no emulation). Metal fixed-function option not admitted.

- `MultisampleRasterOptions::{alpha_to_one,minimum_sample_shading}` via graph pipeline options and `multisample_raster_support`: Vulkan native optional core features enabled only when supported (feature ABI slots 17 and 6), actual pipeline state with finite minimum fraction. Apple native alpha-to-one uses admitted family and descriptor selector; Metal no fixed minimum sample shading. Exact driver/OS acceptance remains local; not a promise of a particular invocation count.

- `Graph::fragment_sample_index_as_float`, `FragmentShader::uses_sample_index`, `NativeDevice::supports_fragment_sample_index`: SPIR-V native `SampleId`/SampleRateShading and MSL `uint [[sample_id]]` exact admitted 2/4/8-sample fragment id; rejects single-sample or vertex use. Vulkan sample-rate feature mandatory and actual requested shading fraction becomes 1.0 per spec; Metal passes sample id to native fragment, no fixed fraction claim. Native runtime validation local.

- `Interpolation::{CentroidPerspective,CentroidNoPerspective,SamplePerspective,SampleNoPerspective}` adds native centroid/per-sample varying interpolation. Vertex/fragment metadata must match; SPIR-V sampling decorations are fragment input only, MSL uses corresponding centroid/sample qualifiers. Sample variants require 2/4/8x rasterization and native per-sample shader feature; no claim of specific invocation partition on Metal.

- `Graph::fragment_with_sample_mask` emits native fragment coverage output: SPIR-V `SampleMask` output array of one 32-bit word and MSL `uint [[sample_mask]]`. Scalar mask is bounded/floored (nonfinite→0) to exact 2/4/8-bit target; ordinary fragment color only, rejects mismatched sample counts and simultaneous alpha-to-coverage. Does not add coverage outside rasterized primitive. Native driver validation remains local.

- `create_depth_cutout_multisample_graph_pipeline`: real depth-only alpha-tested native render pipeline (pure D16/D32, 2/4/8x), retains fragment coverage/sampling but has no color attachment. Optional depth/raster/mask/sample shading uses existing native gates; custom fragment depth, stencil, logic op, alpha-to-one and color-retention options not admitted. Result stores depth samples for later native resolve. Native platform validation local.

- `fragment_multisample_attachments`: native shared output sample mask for 1–4 MRT colors or zero-color writable depth-only MSAA, with optional scalar cutout. Uses the exact target-count pipeline gate; no custom depth output or simultaneous alpha-to-coverage. Single-color convenience delegates to this lowering.

- `copy_buffer_async` / `NativeBufferCopySubmission::{poll,wait}`: actual Vulkan queue submit returns before wait, retains source/destination, command pool and native fence. One in-flight operation per owner; other native work reports DeviceBusy; no presentation overlap. Wait reports timeout separately, completion recycles pool, known loss handled, uncertain completion quarantines and retains resources; drop establishes completion/fallback. General async encoder and multiple outstanding frames remain unadmitted; see Metal counterpart below.
  Native completion contract: Khronos `vkQueueSubmit`, `vkWaitForFences`, command-buffer pending lifecycle. A poll normally returns without blocking, but an unexpected fence error may trigger synchronous queue/device-idle fallback; dropping pending work may wait.

- Metal counterpart uses native retained MTLCommandBuffer + blit encoder commit, status poll/terminal error, bounded timed polling (Metal does not expose timed command-buffer wait) and drop waitUntilCompleted. The owner enforces a single outstanding copy and prohibits overlap with any retained layer/drawable lease. Unknown terminal status quarantines and retains native resources. No new worker, external resource or arbitrary submission. Apple MTLCommandBuffer docs; actual Metal compile/runtime local.

- `copy_buffer_batch_async` validates the same bounded 1–4096 disjoint copy regions as synchronous batch, including global same-buffer source/destination disjointness and native Metal separation rule. One Vulkan command buffer or Metal blit encoder, one retained completion ticket, no CPU staging. Single-copy path shares native recording implementation.

- `execute_buffer_commands_async` / `NativeBufferSubmission`: actual ordered asynchronous batch of 1–64 existing typed graphics buffer fills/copies; native queue/encoder dependencies reuse synchronous executor, holds up to 128 owned resource references, same exclusive owner/fence or Metal ticket. Deliberately rejects image operations (must track deferred layout/init first), general command lists, external resources, concurrent submits. No new arbitrary shader path.

- Vulkan device-owned lazy in-memory `VkPipelineCache` reused across actual native graphics and compute pipeline creation; no import/export of external cache bytes. `pipeline_cache_status` distinguishes not created/available/unavailable/unsupported, `reset_pipeline_cache` destroys safely and retries lazily; driver creation failure (except known device loss) falls back to null cache. No claimed cache hit or speedup before local measurement. Khronos core vkCreatePipelineCache lifecycle. Metal native pipeline archive still unadmitted.

- `NativeRenderPipelineCache` / `create_render_pipeline_cache` / `get_or_create`: bounded owner-specific LRU of native pipelines for color graph descriptors on Vulkan and Metal. Exact full `RenderPlan` and backend-native shader source comparison, no hash collisions or cross-device reuse. Cache hit skips native pipeline recreation; miss compiles normally, source byte budget and 1..64 retained entries cap memory references, eviction never invalidates externally cloned pipelines. Observable hits/misses/evictions, no measured timing claim. Driver allocations/external clones are outside source budget.

- `NativeComputePipelineCache` / `create_compute_pipeline_cache`: owner-local bounded LRU across the existing typed buffer and image-map native compute pipeline families. Exact entire shader metadata + SPIR-V/MSL equality; no arbitrary source code admitted, no extra key shader copy. Hits retain native pipelines, source-byte/ref-count budget, observable hits/misses/evictions. Active owner validation even on hit; external clones/native driver memory excluded from byte budget.

- `execute_buffer_commands_profiled_async`, `gpu_timing`, `vulkan_timestamp_valid_bits`: optional real private Vulkan timestamp query pair in the owned transfer command buffer (top/bottom stages), read after fence/idle completion, no foreign profiling. Counter delta reported as modular raw ticks and valid-bit width; no invented time conversion or guarantee against multiple wraps. Query owner retained through submission, leak/quarantine on unknown completion. See Metal profiling counterpart below. Khronos timestamp query rules.

- Metal profiled ordered buffer submission reads documented native MTLCommandBuffer GPUStartTime/GPUEndTime on completed command only (public selectors checked prior to commit). Reports finite elapsed GPU seconds, not CPU wall time; unavailable/unknown values or error status remain separate timing error. Actual Metal runtime pending local, no cross-platform unit equivalence claim for Vulkan raw ticks.

- `vulkan_limits` / `VulkanDeviceLimits`: actual cached core physical-device limits (image dimensions/layers, vertex/compute/descriptor ranges, render sample masks, alignment, indirect count and device timestamp period) via complete C-layout ABI, not arbitrary byte offsets. Does not expose device identity/UUID, does not widen existing portable admission. `vulkan_timestamp_period_ns` gives actual positive finite tick period for the same owner; modular timing still ambiguous beyond one wrap. Khronos VkPhysicalDeviceProperties/VkPhysicalDeviceLimits official layout. Metal returns None for Vulkan-specific query.

- `metal_limits` / `MetalDeviceLimits`: read-only documented scalar MTLDevice capabilities, checked selector availability for max buffer length, threadgroup memory, recommended working-set size, read/write texture and argument-buffer tiers, unified memory. None indicates unavailable native property; no inferred values or hardware identity. Recommended working set is advisory, not a hard allocation limit. No arbitrary selector access or private device data. Apple docs for MTLDevice properties; native Metal validation remains local.

- Vulkan native capability reports are now used before descriptor/pipeline creation: actual per-stage and per-set descriptor type counts, storage/uniform range and offset alignment, vertex binding/attribute/stride, color outputs and framebuffer sample masks, ordinary buffer-compute workgroup size/count. Portable caps remain stricter where applicable; driver-specific limits are not inferred from defaults. No new unsupported dispatch path.

- `create_host_buffer_with_preference` / `HostBufferAllocation`: explicit cached-read or upload preference on owned coherent Vulkan allocations (cached / uncached type preference with compatible coherent fallback and actual property flag report); native Metal default/write-combined CPU mapping options and `cpuCacheMode` readback. Buffers remain zero-initialized and safe existing HostVisible placement; no noncoherent mapping or caller address. Upload preference is not a speed guarantee and write-combined reads may be slow. Pooling by descriptor/placement does not promise to preserve preferred cache mode; request a fresh preferred allocation when needed.

- `with_host_buffer_bytes` / `_mut`: scoped borrowed byte slice of an existing initialized app-owned HostVisible allocation, no extra CPU copy, no raw pointer/foreign memory. Exact portable+native range and owner validation; mutable immutable-index path rejected; per-owner Busy guard blocks reentrant native work/aliases until callback returns and is unwind-safe. Higher-ranked callback lifetime prevents safe slice escape. Only ordinary coherent Vulkan/shared Metal buffers, no noncoherent or private/native address API. No performance timing claim.
 The initial scoped borrow path excludes retained presentation leases, like asynchronous transfer, and exposes only a Rust slice; callers receive no raw address API.

- `host_buffer_cache_mode` reads actual owned host allocation policy (Vulkan retained memory property flags / Metal documented cache selector), including default and pooled buffers; device-local yields None. `acquire_pooled_host_buffer_with_preference` selects exact descriptor/owner/host placement plus actual matching cache mode, keeps mismatched entries for other callers, otherwise allocates with explicit preferred/fallback policy and reports the actual mode. No allocation performance claim; existing generic pool behavior unchanged.

- `upload_buffer_from_staged_bytes` / `read_buffer_with_staged_bytes`: app-owned native transfer with direct scoped host staging slice (producer before submit, reader after confirmed completion), explicit cached/upload policy and descriptor-bound caller-supplied zeroed pool reuse. Exact aligned source/destination range, ownership, pool byte budget and host borrow/presentation admission preflight. No raw addresses, callback GPU work, additional CPU Vec or assumed throughput. Optional recycling failure does not invalidate a completed copy.
