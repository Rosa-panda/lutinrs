# #182 local handoff — r188 foundation

Branch `three/modeling`, existing draft PR [#182](https://github.com/Rosa-panda/lutinrs/pull/182), pure std Rust crate `lutinrs-three`. The library is an **implementation-in-progress**, not a completed Three.js replacement. No changes to the base main branch; animation and native real-time renderer remain separate future branches (#184 and #185). Most code in the post-`c9b847c` pass remains **source-written, without functional cloud acceptance**. At the maintainer's explicit later request, the finite mesh Boolean replacement was compiled and selectively exercised on a Linux host; see [BOOLEAN_ACCEPTANCE.md](BOOLEAN_ACCEPTANCE.md). This is not a validation of unrelated modeling/renderer features, devices, or the whole workspace.

## Latest Boolean implementation

The original infinite supporting-plane fragment algorithm has been replaced by finite-segment constrained triangulation with explicit geometric-feature identity. See [Boolean acceptance](BOOLEAN_ACCEPTANCE.md) for exact host results, synthetic source/seed, known f32 precision rejection, bounds, and how to reproduce. Earlier chronological sections describe previous implementations, not current constraints.

## What is present

| Area | Source paths | State |
| --- | --- | --- |
| Numeric geometry | `math.rs`, `math_extended.rs`, `math_ops.rs`, `vector_ops.rs`, `math_adapters.rs`, `color_style.rs` | Value/operator math, matrices, quaternion/Euler, bounds, ray/plane/triangle/SH, CSS color, many r188 direct methods; f32 storage and checked Rust errors differ from JS. |
| Mesh authoring | `geometry.rs`, `geometry_extended.rs`, `attributes.rs`, `primitives.rs`, `primitive_groups.rs`, `shape.rs`, `curves.rs` | All 21 core geometry constructor families named, typed/interleaved/index/morph/range data, static morph weights/names/baked geometry, many options, normals/tangents, transforms, curve/path/shape/extrusion; precise remaining signature gaps in parity ledger. |
| Scene/objects | `scene.rs`, `objects.rs`, `arena.rs`, `core.rs`, `cameras.rs`, `lights.rs`, `fog.rs`, `helpers.rs` | Owned Scene/Group/Mesh/line/point/sprite/instances/batch/LOD/clipping descriptions, traversal/reparent, optional generation-safe arena handles, per-instance matrix/color, layers/typed rays, cameras, area/SH/punctual lights and shadow descriptors, helper geometry. |
| Materials/textures | `materials.rs`, `textures.rs`, `targets.rs`, `runtime.rs`, `hdr.rs`, `tga.rs` | Conventional material classes and state contracts; CPU color/data/mip/cube/array/volume/depth textures, UV and sampler, render-target data, events/timers/uniforms. |
| Local loaders/GLB | `loaders.rs`, `glb.rs`, `import.rs`, `json.rs`, `png.rs`, `png_decode.rs` | Embedded static .gltf JSON + supplied buffers / GLB parsing and export, triangle/strip/fan/line/point, sparse/normalized UV+color, standard PNG PBR maps and scalar and texture KHR physical extensions, static named morph resources and weights, camera/punctual and custom area/SH extras, raw pixels, local SVG filled paths, HDR/RGBE, TGA, DDS BC1–5 decode, OBJ/STL/PLY geometry and exporters, native Three JSON static output, progress/cache. |
| CPU modeling preview | `studio.rs`, `spatial.rs`, `sdf.rs`, `convex.rs`, `mesh_cut.rs`, `mesh_cut_cap.rs` | Four fitted orthographic views, explicit camera homogeneous-clipped triangles and line/point/sprite previews, PBR/selected simple models, per-map UV0–3 and COLOR_0 alpha, direct/approximate indirect sheen, mapped properties, procedural/authored environment, punctual and sampled area/SH, BVH shadow/AO visibility, PNG; approximate mesh-to-field Boolean and smooth union/cut color; separate convex B-rep halfspace/intersection/difference pieces; bounded nonconvex planar clipping with matched cap loops/holes and cut material/color, not arbitrary mesh-vs-mesh CSG. |

## Local first pass

On the local branch, use the normal Cargo workflow:

```sh
cargo fmt -p lutinrs-three --check
cargo check -p lutinrs-three
cargo test -p lutinrs-three
cargo clippy -p lutinrs-three --all-targets -- -D warnings
cargo doc -p lutinrs-three --no-deps
```

These commands are **suggested local work, not passed results**. The exact old head `c9b847c` was validated with 27 tests × Linux/Windows/macOS, ARM Android/iOS cross-target checks and real synthetic consumer examples. No later run qualifies that expansion. Latest naturally triggered host workflow results reported by the maintainer stopped at formatting; they are not behavioral test failures or passes. Existing PR workflow retained, redundant branch-push trigger removed without disabling checks. The current code-only commits require compile/fmt/clippy repair as needed; new APIs and algorithms need actual local behavioral and visual acceptance. Do not conflate static symbol counts with completion. `THREE_R188.md` contains subsequent source-stage entries and exact API limits.

Prioritize local feature checks for (1) GLB buffer/PNG input and PBR map dimensions/color-space/UV orientation; compare with Khronos validator and external viewer, (2) projection/clipping/normal orientation and texture perspective interpolation, (3) geometric shadow/AO and bound behavior, (4) typed attribute precision, mirrored transforms, scene reparent paths and morph bounds, (5) closed mesh CSG field and intended resolution, (6) original consumer model examples using public docs, including `cargo run -p lutinrs-three --example packed_assets -- output` (verify `pose_a`/`pose_b` directly have `mesh` and per-primitive material names, and floor-aligned animal geometry).

## Remaining work by responsibility

- **#182 modeling foundation:** exact constructor/method argument semantics and remaining source rows, complete shape/curve/tangent edge cases, robust arbitrary exact triangle-mesh constructive Boolean (grid field is approximate; convex B-rep subset rejects concave/nonmanifold inputs and does not fuse arbitrary difference pieces; no arbitrary exact topology), richer material/GLB extension texture codecs, full normalized/sparse/interleaved GLB accessor semantics and quantized/tangent/multiple channels, remaining indexed material group cases, authored tangent interpolation, additional Three JSON custom constructor, texture and object cases, GLB trim and texture transform semantics, full advanced physical CPU material rendering; additional advanced physical rendering features and broader codecs.
- **#184 animation:** Bone, Skeleton, SkinnedMesh, all animation tracks, interpolants and blending/binding/mixer/clip/action, motion channels and animated glTF, SkeletonHelper.
- **#185 real-time renderer:** typed backend and renderer API, actual GPU target/depth/stencil/MSAA/bindings/draw pipeline, WebGPU/WebGL native equivalent shader/TSL graph, material nodes and full physical shading, LTC/PMREM, filtered shadow atlases, real-time camera/LOD/clipping/sprite/points/instance rendering, renderer stages and storage resource descriptors.
- **Addon/platform adapters:** explicit caller-provided integration for local assets and native input/display/audio interfaces; no browser global or implicit external I/O dependency. Addon leaf names are listed, not blanket implemented.

Source references: [r188 module parity](THREE_R188.md), [core export ledger](THREE_R188_EXPORTS.md), [individual math methods](THREE_R188_MATH_METHODS.md), [ordinary core methods](THREE_R188_CORE_METHODS.md), [TSL/Nodes inventory](THREE_R188_TSL_EXPORTS.md) and [Addons inventory](THREE_R188_ADDONS_EXPORTS.md). All compare the pinned official commit `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`. Algorithms are original Rust; references retain upstream MIT attribution and standard format conventions.

No cloud benchmark or real device claim is made for the expanded draft.

## API discovery

Crate-local [API.json](API.json), [API.md](API.md), [ARCHITECTURE.md](ARCHITECTURE.md), [llms.txt](llms.txt) and README identify the ordinary modeling export surface, Cargo package `lutinrs-three`, Rust import `lutinrs_three`, native platform intent and examples. Root/global cargo-api multi-package registration is deliberately separate local integration work, not completed by this draft.

The local `mesh_cut` example targets the nonconvex plane-cut subset using a synthetic torus and an off-center cut. Run it after exact-head compilation; inspect both closed geometry reports, cap hole boundaries, source gradients/UVs and opposite cap normals/materials. It has not been run here.

## Expanded ordinary source blocks (through the 1501bc0 snapshot and next grouped-sweep stage)

- `curve_records.rs`, `shape.rs`, `curves.rs`: reusable arc-length table, native Path/Shape/CurveRecord3/CurvePathRecord3 local records, Shape resource tables, TubeGeometry built-in curve and open curve-sweep extrusion records, named cap/side grouping.
- `buffer_json.rs`: raw typed/interleaved records and bounded local packed decoding, Float16/usage, instance-count descriptor. Per-instance-rate attribute import is explicit unsupported rather than flattened.
- `texture_json.rs`: raw 2D/cube texture descriptors and source UUID table, no nonlocal image resolution. MaterialPatch/TexturePatch typed partial replacement, public authored UV ordering distinct from internal sampler.
- `mesh_text_import.rs`: strict ASCII STL named solids and OBJ authoring with simple concave planar polygons, relative indices, smoothing/UV/color and named material groups. Existing binary/legacy methods unchanged; use `parse_auto` / `parse_authoring`.
- `morph_objects.rs` and `objects.rs`: static typed line/point/instance morph authoring with explicit bounded native baked views (not live Node/renderer animation). LOD UUID-linked records, crossfade authoring weight; CPU preview explicitly rejects crossfade.
- Core-method ledger correction 428b5a6 added actual missing adapters with verified source diff. The manifest 373 source-declared names matches the crate-root source, not compiler proof or behavior parity. Direct-core-method ledger has no unclassified placeholder rows but does contain partial, deliberate native alternatives and later renderer-stage entries; broad r188 export/TSL/addon gaps remain.

Local order after compilation: record round-trip with synthetic grouped shapes/curves/LOD/textures and raw/interleaved attributes; strict OBJ/STL fixtures; static line/point/instance morph export from explicit native views; then behavioral/visual comparison with original r188. Do not infer current host/mobile validation from old c9b847c results or from source manifests. Remaining exact arbitrary mesh Boolean, advanced shading/texture codecs, full renderer and animation responsibilities above still apply.

## Future native graphics coordinate and clip-space bridge (#185 integration only)

Static source comparison with the reserved native GPU foundation: this crate's baseline Camera uses right-handed +Y-up NDC and OpenGL-style homogeneous depth range −w..w; the GPU foundation's Vulkan positive-height viewport uses native 0..w depth, while its Metal lowering already flips the vertical coordinate. The eventual single conversion boundary should map OpenGL clip coordinates `(x,y,z,w)` to `(x,-y,(z+w)/2,w)` for the positive-height Vulkan/native 0..1 raster convention. Camera ZeroToOne projections need only the Y flip, not a second depth mapping. Metal lowering must not apply a duplicate Y flip. Keep existing #182 camera and CPU renderer defaults unchanged until the real #185 integration after its merge gate. This is a source-level contract, not a validated rendering result: locally compare asymmetric triangle orientation, near-plane clipping, depth/reversed depth, mirrored winding/culling, screen-space picking/rays and pixel row order. Do not wire this into either unrelated branch prematurely.

## Additional source-only material/asset work

The later source stages add explicit EXT_mesh_gpu_instancing import/export, r188 rough diffuse/retroreflectivity and inherited material map descriptors, CPU geometric shadow reception and photometric/spot projection, local Type C IES, KTX1 and explicit-VkFormat non-supercompressed KTX2 mip sources, local 3D LUTs and PCD ordinary point-model data. These are source changes, not current tested builds, full format compliance or renderer parity. Run exact-head local formatting/compile first. Then compare local IES interpolation, texture authored mip levels/orientation/data-format cases, LUT domain and storage/sampling, point attributes and LZF packed fixtures; use only caller-provided original data. Basis/UASTC, additional supercompression, codec families, arbitrary robust exact mesh Boolean and GPU stages remain open. The crate manifest lists source declared names, not compile/test evidence.

## Later ordinary modeling utility source stages

- `mtl.rs` and `mesh_text_import.rs`: explicit local MTL resources and named OBJ/STL group composition; check material slot order, texture transform and preserved authored names/metadata.
- `geometry_utils.rs`: typed concatenation/group policies, morph-aware vertex welding, strips/fans, shared interleaved record remap, static morph bake, bounded creased normals, and native angle-weighted corner tangents. The MikkTSpace-named function adapts a caller's actual solver only; the built-in solver is explicitly independent and not exact MikkTSpace. Test mirrored tangent seams, morph slot preservation, draw range and normalized scalar precision locally.
- `surface_sampler.rs`: immutable weighted ordinary triangle surface distribution; locally verify known-area/weight distributions and interpolated attributes, with caller random inputs.
- `hull.rs`: finite point-set convex hull with independent manifold/support-plane checks and bounded incremental construction; this is not upstream Quickhull parity, exact predicates or arbitrary exact mesh-vs-mesh CSG. Check nearly coplanar and near-tolerance cases locally. The arbitrary mesh Boolean remains unfinished, despite earlier convex and nonconvex plane-cut subsets.
- `parametric.rs`: explicit f64 surface function/derivatives or normals, regular UV mesh, plane/Möbius/Klein functions; validate derivative singularity rejection and seam orientation locally.
- `decal.rs`: static six-plane oriented-box clipping, projected UV, world normal/color interpolation and mirrored winding; locally compare transformed and clipped triangles and empty results.

All these are later source-only code stages. First run exact-head local formatting/build and independent fixtures. Animation #184 and real-time renderer #185 remain separate merge-gated responsibilities; no current cloud verification or broad implementation-completeness claim.

- `jpeg_decode.rs` adds bounded baseline local JPEG and `GltfImageInput::Jpeg`/data URI/GLB bufferView paths in `import.rs`. Verify standard baseline grayscale, 4:4:4/4:2:2/4:2:0 odd-size crops, restart markers, chroma reconstruction and malformed tables/truncation against independent local decoder fixtures. Baseline multi-scan and admitted SOF2 progressive now have separate source paths. Verify DC/AC first and successive refinement, EOBRUN/zero-run and restart boundaries against independent local progressive fixtures. Strict complete band progression only; incomplete progression, unsupported tables/arithmetic/CMYK remain explicit unsupported. No current compilation/runtime result.

- `jpeg_encode.rs`: bounded original JFIF sequential writer with grayscale/RGB/opaque RGBA, quality/subsampling/restart options and histogram Huffman. Verify independent decoder interoperability, DC-only and textured blocks, all three subsampling modes, odd dimensions, restart and alpha rejection. Existing GLB exporter remains PNG. No current cloud verification.

- Opt-in `GltfContainerOptions`/`GltfTextureEncoding` permits JPEG for opaque color maps only; native defaults and alpha/data maps stay PNG. Verify GLB image MIME and view lengths, opaque color decode, nonopaque/data map PNG, and explicit GPU-instanced container/exporter composition locally.

- KTX2 explicit VkFormat outer Zlib now supported as a bounded local mip inflate (one-byte alignment; per-level <=64 MiB, total <=256 MiB). Verify exact level data against independent KTX tools; Basis/UASTC/Zstd still unsupported.

- `exr.rs` local HDR source: bounded single-part scanline NONE/RLE/ZIPS/ZIP, original UINT/HALF/FLOAT channel values/windows/header. Explicit finite RGB/Y or chosen channels into F32 TextureImage. Verify increasing/decreasing chunk ordering, negative data-window origin, raw fallback, odd byte predictors, mixed channel types and unsupported codecs against independent local OpenEXR fixtures. No cloud testing.

- EXR PXR24 additional admitted scanline mode preserves UINT/HALF and restores FLOAT upper24 bits; verify precision and raw fallback with mixed-channel local fixtures. PIZ/B44/DWA still unsupported.

- EXR B44/B44A added via bounded 4×4 HALF block decode with pLinear inverse and uninterpreted UINT/FLOAT channel words. Independent local fixture comparison needed for flat tags, cropped blocks, mixed channels, raw fallback and numerical pLinear mapping. PIZ/DWA remain unsupported.

- EXR PIZ admitted single scanline path: independent Huffman/bitmap/14-/16-bit wavelet. Validate local standard PIZ fixture for mixed word planes, full 16-bit compact ranges, odd width/last chunk, table lengths and raw fallback. DWAA/DWAB and other codecs remain explicit unsupported. No active cloud tests.

- `exr_export.rs` and `zlib_encode.rs`: original local HDR write NONE/RLE/ZIPS/ZIP, explicit sample type or preserved raw channels, windows and metadata, valid raw-block fallback. Fixed-Huffman LZ77 uses bounded match search/32KiB dictionary/stored fallback, no change to prior PNG default. Verify independent local EXR reader with half/float/uint, chunk line orders, predictor and compression fallback, and RFC1950/1951 decoder interoperability. No cloud tests.

- EXR one-level tile read added, crop edge tile extents and write into data-window coordinates across all admitted codecs. Test independent local random/decreasing-order tiles and invalid tile/level/offset headers. Remaining mip/ripmap/deep/multipart not decoded, exporter remains scanline only.

- Explicit lossless `encode_png_rgba8_compressed` and `GltfTextureEncoding::CompressedPng` use adaptive scanline filters and bounded native DEFLATE; original stored-PNG behavior unchanged. Compare independent pixel decode and actual size/timing locally, no cloud benchmarks.

- `spatial_shapes.rs`: OBB and Capsule addon volumes with bounded exact geometric queries (within floating-point precision); check tiny boxes, tangency, reflected affine and oriented capsule cases locally.

- `noise.rs` and `color_addons.rs`: procedural gradient noise and HSV/scalar LUT; compare Perlin reference lattice and supplied deterministic simplex tables locally, including negative coordinates and simplex boundaries. Browser canvas is an explicit native byte-strip adaptation.

- `mikk_triangles.rs`: native triangle-only Mikkelsen grouping/projected weighting rules; `compute_mikk_triangle_tangents` takes the normal-map UV attribute name and sign option. Compare with canonical C and bevy_mikktspace 1.0.0 default, no parity claim. Quad triangulation origin, legacy edge sorting, zero fallback and exact f32 rounding remain deliberate gaps/strict behavior.

- `compute_material_mikk_triangle_tangents`: use explicit fallback UV channel and sign for typed multiple-material models. Check group order, same/different selected UV charts, incompatible clearcoat normal maps, authored normal scalar precision and unchanged GLB behavior when not invoked.

- `modifiers.rs`: native conforming-on-matching-edges tessellation, explicit residual length report, nonindexed output. Local check shared seam coordinates, winding, length cap, material groups, typed color and UV interpolation; tangent/morph recompute required.

- `EdgeSplitModifier`: sharp-edge fan split with union-find and area-weighted normal rebuild; compare indexed cube, folded/smooth strip, disconnected fans, material groups and normalized normal channels locally. Existing tangents/morphs require a separate policy.

- `simplify.rs`: endpoint QEM SimplifyModifier with topology, seam, material and normal-flip guards; compare smooth sphere, open boundary, seam-heavy model, nonmanifold and tetrahedron cases, group-preservation/attribute loss, reported error and real LOD appearance locally. No meshopt/Hausdorff or arbitrary intersection guarantee.

- `spatial.rs` nearest point, `intersect_box`, `intersect_sphere`: local checks for tangency, empty BVH, equal distance tie, limit handling, nearest reference triangles and oriented input. Not an octree response solver.

- BVH `intersect_capsule` and `intersect_obb` add native exact-within-precision overlap for finite swept-sphere and oriented box. Local cases: tangent triangle, parallel segment over a face, degenerate axis segment, reflected OBB and edge contact. No collision response claim.

- Native `Octree`/`OctreeOptions` in `spatial.rs`: spatial subdivision without duplication, bounded broad/narrow queries, checked build state and static authored graph extraction. Local check spanning/degenerate boxes, layer filters, transformed instances, sorted IDs and source backface policy. Upstream penetration response and LOD/deformed surface absent.

- `tiff.rs` local TIFF texture decoder: test endian/IFD chains, palette, packed grayscale, RGBA and alpha association, orientations, planar strips, PackBits, early-change LZW and predictor/Deflate against an independent TIFF reader. Explicit higher precision page selection; unsupported layouts reject.

- TIFF tiled `TiffStorage` and planar/full padded tiles now admitted; compare partial right/bottom edges, compressed tiles, palette/predictor and multi-plane order locally.

- `TiffContainer::BigTiff`: bounded version43 metadata/offset reader; test little/big-endian LONG8 strip/tile arrays and page offsets, no >128 MiB streaming claim.

- TIFF F32/HDR sample preservation and predictor 3: compare little/big endian literal float and shuffled significance planes, chunky/separate rows, padded tiles, finite HDR RGB/alpha, default RGBA8 clamp. No nonfinite float or other float precision support.

- `PLYLoader::parse_typed` / PlyReadOptions: native points, quads, property aliases/custom scalar tuples and per-face UV/RGBA, preserve legacy triangle API. Compare ASCII and binary endian variants, face ordering, UV/color overrides, custom raw numeric type and invalid polygon rejection.

- Typed PLY export supports original scalar types/mapped custom properties, RGB(A) encoding choice, points and triangle index semantics; compare round trips with typed loader for every supported scalar/endianness, and explicit drop restrictions. No scene-world traversal yet.

- PLY scene/node exporter: local compare world matrices, mirrored face winding, normal transforms, static morphs, instances/colors, mixed mesh and point output, missing-channel fill/reject policy. No material hierarchy or renderer/animation parity.

- `stl_color.rs`: typed nonindexed STL ASCII/binary, source-preserve facet normal option, named ASCII groups, Magics/explicit VisCAM color and alpha. Compare color bit order/header fallback, ASCII/binary solid detection and malformed facet fields locally; existing strict APIs unchanged.

- Explicit STL Magics export with 5:5:5 facet color and 8-bit header alpha, original plain STL unchanged; test external loader bit order/header fallback and quantized color round-trip, alpha mismatch and attribute drop checks.

- `OBJLoader::parse_mixed` retains triangle mesh documents and separate typed line/point parts; verify negative indices, line UV and RGB, point-only v fallback, object/group/usemtl labels, and legacy surface parser equivalence. Native LineObject conversion with UV/color remains a separate renderer integration concern.

- Mixed OBJ ordered records and `OBJExporter::parse_mixed_document`: locally round-trip interleaved face/line/point records, object/group/material and smoothing state, UV/normal seams, line UV/color, negative input indices converted to positive output, and explicit lossy-data rejection.

- `tone_mapping.rs` and StudioDisplaySettings: independent No/Linear/Reinhard exposure, legacy curve preserved explicitly by StudioDisplaySettings::legacy(). Compare old byte outputs at legacy defaults, linear HDR/no mapping/bypass, one sRGB encoding, explicit background mapping and camera/four-view settings locally. Advanced vector curves next; not #185 renderer parity.

- Advanced CPU display tone curves: Cineon, ACESFilmic, AgX, Neutral, explicit custom callable. Validate gray steps, saturated HDR RGB and exposure against pinned r188 shader numeric reference; check displayed sRGB only once and legacy preview samples separately. AgX optional Look not implemented, GPU integration #185 remains gated.

- `environment_sh.rs`: local compare constant environment (only l=0), axis-signed face lobes, solid-angle sum4π, rotations, equirectangular flip/orientation and HDR coefficient energy; `LightProbe::from_environment` returns authored independent probe (avoid adding twice atop same environment if not desired). No specular PMREM/renderer or cloud validation.

- Analytic SH band rotation: compare `rotated(q).get_at(n)` with original at `q.conjugate().rotate(n)`, identity and quarter turns, and direct environment quadrature. Native approximation limited by stored f32/r188 rounded basis.

- `nurbs.rs`: evaluate clamped/unclamped knots, repeated interior knots/right-sided derivative, rational quadratic circle, linear tensor surface and identity volume, derivative/normal/jacobian, signed weights near singularity; local exact reference and grid topology checks. Native active knot domain and f64 controls differ from unbounded JS overloads.

- NURBSCurve JSON direct/CurveRecord3 path registration: compare r188 clamped first/last knot indices, explicit trim, knot/control f64 values, generic Tube/Extrude record use, analytic tangent and malformed/arc-length rejection locally.

- `curve_extras.rs`: all 14 r188 authored mathematical curve addons with analytic dual-number tangents. Compare positions/scale, seam/closed nature, cusp fallback and TubeGeometry use locally; no broad JSON auto-registration.

- Closed arbitrary section sweep: `ExtrudeGeometry::try_from_closed_curve` / grouped variant, transported closure frames, material slot 1 only, perimeter/path UV seams with canonical welded normals. Validated planar holes and bounded mesh; self-intersection not proved. Local compile and asymmetric section/annular seam/winding checks pending.

- VertexNormalsHelper and VertexTangentsHelper produce actual static line segments in explicit world coordinates with authored typed attributes, correct inverse-transpose vs forward linear direction maps under nonuniform scale, tone mapping disabled in material. Rebuild operation preserves existing line object/material; zero-length directions and missing attributes reject. Local test pending.

- ShapePath native r188-style nested nonzero/evenodd fill classification retains original Path curves, uses bounded sampled containment and rejects crossing/touching polygons. Typeface JSON FontLoader/Font/TextGeometry parse endpoint-first m/l/q/b operations, retain scalar Unicode glyphs and layout, '?'/newline, RTL/TB reversed scalar ordering, grouped cap/side extrusion. No shaping/kerning/bidi algorithm, bundled font or TTF decoding; unsupported/invalid geometry returns error. Local validation on caller fonts pending.

- Native TTFLoader: standalone non-variable TrueType sfnt glyf/loca, cmap 4/12, raw design units, metrics and UTF16 family name, simple implied quadratic points and composite affine/real-point attachments, optional winding reversal and selected glyph decode. No TTF hint bytecode execution, phantom attachment points, variable/CFF/collection/WOFF, shaping or embedded font assets. Typeface JSON now also accepts explicit z close. Local comparison with font tools required.

- Font::to_typeface_json emits bounded ordinary typeface JSON from native outlines/design units for interchange, including z closure and Unicode scalar keys; no reconstructed metadata or hinting. Local round-trip required.

- Ordinary WOFF1 TrueType packaging now admitted via TTFLoader: bounded original SFNT size, sorted unique directory, disjoint aligned ranges, per-table zlib/raw, checksum verification and reconstructed head sum adjustment. Metadata/private blocks not decoded. WOFF2/Brotli/other font flavors still unsupported. Local test pending.

- Multi-shape open/closed curve extrusion (including grouped side-only closed mode) and TextGeometry::new_on_curve/new_grouped_on_curve. Depth replaced by explicit Curve3, path bevel rejected; separate shapes are not CSG-unioned. Local validation pending.

- TTC v1/v2 native collection support: TTFLoader::face_count/face_family_name, parse_face/parse_face_chars select explicit index without platform or locale assumptions, use absolute collection table offsets. Count/name are metadata only; CFF/CFF2/variable outline decoding remains unsupported, no promise all system CJK fonts work. Optional DSIG extent checked, not cryptographically verified. No fonts included; local selected-face comparison pending.

- Static OpenType CFF1 Type2 subset (including CID FDSelect 0/3 and local/global subroutines) integrated into TTFLoader's selected TTC/OTC faces, single OTTO and WOFF1. Bounded operands/stems/work/depth, native cubic paths, flex curves, standard deterministic arithmetic/stack operators, skip declared hint masks (no hint execution), common Top FontMatrix and hmtx metrics, optional reverse. Nonidentity FD matrix, random/seac, CFF2/variable, exotic unsupported operators/overlaps rejected; no font assets. Local CJK CFF face comparison required.

- Static KHR_materials_variants import: original root names/order, explicit index selection for GLB and local JSON with caller resources, validate all primitive mappings and duplicate variant assignments, unmapped/default material unchanged, preserve other extensions for existing strict importer. Resolves one owned scene snapshot (not runtime variant registry or re-export). Local validation against Khronos variants sample required.

- Explicit r188-only material extension opt-in import/export for native diffuse roughness and bump factor/linear maps, optional variant selection and existing UV/resource paths. Old glTF default rejects these extensions, export opt-in only, retroreflectivity still unsupported, no Khronos ratification claim. Local round-trip/renderer verification pending.

- Native scalar EXT_meshopt_compression raw decoder, a0 attribute lane/sentinel blocks, e1 triangle edge/vertex FIFO, d1 dual-baseline indices, octahedral/quaternion/exponential filters. Explicit header/stride/count/tail/undefined FIFO/size/LEB checks. No v1 vertex/KHR newer streams or encoder/SIMD claim; local upstream oracle comparison and glTF bufferView connection pending.

- EXT_meshopt_compression connected to native GLB/local JSON reader: compressed local buffer ranges, parent fallback and missing required-extension placeholder validation, bounded aggregate output, ordinary accessor/typed material paths, original view offset mod4 preserved. No URI fetch; KHR newer codec/vertex v1/encoder still pending. Local reference-file/imported attribute comparison required.

- Explicitly marked fallback buffers with a URI may remain unloaded when all references are compressed, per EXT contract; URI-free missing buffers still require declared required extension.

- Explicit independent KHR_meshopt_compression RC raw decoder: a1 control headers (zero/literal/0/1/2/4/8-bit sentinel lanes), byte/16-bit zigzag and rotated 32-bit XOR channels, zero tail/header padding, YCoCg COLOR including alpha expansion. Existing EXT decode untouched, RC document integration separate, no ratification/encoder/SIMD claim. Local codec oracle required.

- New native `boolean_closed_mesh`/BufferGeometry::boolean_with is a first nonvoxel arbitrary-oriented-surface arrangement with actual triangle face fragments, union/intersection/difference, coplanar-edge partition and deterministic coincident ownership, two-sided volume classification, per-face material tables and optional reversed cutter material/color, interpolated legacy UV0/normal/RGB. Exact geometric nodes separate from corner attributes, numeric-only near-node weld with ambiguous features rejected, conform T-junctions, directed edge/vertex link/volume and bounded triangle self-intersection checks on input/output. Scalar work/feature-size limits and f32/f64 tolerances; no proven exact arithmetic/robust arbitrary-size CSG, typed custom channels or full degeneracy guarantee. Local acceptance priority: disjoint/contained/identical/face-touch; concave overlap; coplanar overlapping triangles; UV/normal seams, cut material, near tangencies and malformed/nonmanifold cases. No cloud test.

- Boolean continuation: adaptive source-vertex orient3d sign expansion for nearly coplanar represented points (uncertain nonzero distances reject), canonical edge interpolation direction, pairwise shared anchors registered before conformed retained boundaries. Additional constraint work accounted. Still floating intersections/output tolerance, not exact construction; local verification pending.

- Boolean corner provenance now public (left/right source face, barycentric coordinates, reversal/cut). Typed adapter Boolean retains matching scalar layouts on UV0–3/RGBA/ordinary arbitrary continuous channels and normalized integers, tangent XYZ orthogonalization and reversed W on cutter faces; discrete nonnormalized integer IDs must remain constant at interpolated vertices. Source per-face groups preserved, optional cut RGB leaves alpha, known missing UV/color defaults only; morph/skin/partial draws/material group gaps, mismatched custom channels and nonrepresentable f32 positions explicitly rejected. No live transforms; local source/corner attribute comparison pending.

- Real CPU radius-induced soft visibility: per-light precomputed Vogel disk using ShadowParameters.blur_samples; radius/map texel footprint, directional parallel BVH rays at receiver tangent offsets (orthographic shadow projection or caster bounds), finite emitter disk sampled ray direction + actual endpoint distance; averaged intensity on ordinary and shadow-only receiver. radius0/samples1 retain hard central ray. CPU approximation of r188 PCF, no GPU shadow map parity. Existing aggregate ray budget still separate next tuning stage, local render acceptance required.

- CPU studio work limits: independent bounded ray count, BVH work, per-ray work, raster and visibility sample caps; automatic resolution/requested taps/caster count sizing with hard 64M rays/1.2B BVH work/131072 per-ray/200M raster+visibility each per view, explicit *_with_work_limits reports and distinct BudgetExceeded guards. AO golden-angle f32 coefficients precomputed once per view, exact conservative root ball/bundle misses avoid whole ray families with clear certificates; any-hit child slab retest removed (work count semantics/nearest path retained). No silent sample reduction, no guarantee every 1024×16 scene fits. Real local timings/quality pending.

- For ray-lit CPU previews only, opaque visibility prepass (orthographic and homogeneous-clipped camera path) records stable winning source triangle/piece per pixel after opaque lines, tests alpha cutout if needed, then lights only winners (original depth tie rules and transparent pass retained). Separate visibility/raster budgets in work report; no-ray path unchanged. Source-only reduction of opaque overdraw ray demand, local equivalence and measured render speed pending.

- CPU preview defaults now use RGB-vector PBR Neutral at exposure 1 (preserves midtone chroma and compresses peaks), and the implicit light rig uses darker surroundings plus roughness-filtered anisotropic HDR softboxes and a rim strip rather than near-uniform reflected illumination. Explicit scene lights/maps remain authoritative; `StudioDisplaySettings::legacy()` selects the old tone curve and implicit rig. `three_default()` still selects r188 NoToneMapping. This is a proposed source-level visual improvement, not a tested match to Bevy PMREM or a measured fix for the reported gray image.

- Smooth-field meshing now generates per-vertex analytic shading normals for spheres/capsules/radial ellipsoids/boxes and propagates unnormalized gradients through selected hard Boolean branches and the exact polynomial smooth-min derivative. Existing grid positions, color interpolation and closed triangle topology preserved; undefined/tied/mesh-distance leaf or opposite geometric normal falls back to geometric normals. This should remove a source of grid-triangle faceting without increasing resolution, but silhouette faceting, sharp CSG seams, and field approximation remain. No cloud render/test; local compare previous fox and blended tree at same resolution.

- `Sdf::mesh_refined` adds explicit 1–12 safeguarded bracketed secant iterations for each canonical crossing edge, using the true nonlinear field inside a protected endpoint interval, retaining the best residual and original lattice topology. The old `mesh` path retains initial crossing positions. Shared edge cache, finite checks, closed mesh and orientation guard remain; overall refinement sample work bounded at 120M leaf equivalents, returns TooLarge instead of silently trimming the grid. Not adaptive meshing or proof of preserving all unresolved sub-cell features. Compare silhouette at equal cells locally; no cloud test.

- Mesh boundary Boolean broad phase uses a balanced f64 AABB hierarchy for input/output pair validation, opposing triangle candidates, and exact old surface ownership predicates. Aggregate bounds are expanded by the same tolerance; original narrow-phase triangle relation and opposite-face clipping order retained. Deterministic median split, explicit bounded build/visit/leaf work, no approximate primitive culling, no change to oriented solid-angle classification yet. This addresses poor work scaling when triangles are spatially separated; highly overlapping input still has quadratic worst-case and explicit limits. Source only; local exact old/new outputs and work counters required.

- Boolean fragment and shell classification now first queries two agreeing, numerically unambiguous independently directed signed ray crossing sums using the f64 BVH (exit +1/entry -1), after the original surface ownership check. Near-parallel projections, edge/vertex/near-start hits, differing counts, or non-{0,1} sums take the previous full compensated solid-angle classifier. AABB expansion and rejection margins use the existing tolerance; no arbitrary perturbation of source geometry. This is combinatorial winding for closed embedded oriented surfaces with conservative floating guards, not proof of exact arithmetic or all degeneracies. Local cross-check against old winding and complex concave/nested input required; no cloud test.

- Nonlegacy CPU previews prepare per-texture order-2 SH cosine irradiance once per render / shared four-view sheet, with one normalized diffuse BRDF factor and the existing world-to-texture rotation. Decoded up-to-131,072-texel environments use exact solid-angle weights with texel-center integration; larger textures use 64×128 equal-solid-angle stratified quadrature (tiny highlights may be missed). 4,194,304 total evaluations/256 unique textures hard preparation cap; original LegacyStudio five-tap diffuse stays for comparison. Specular roughness lobe remains five directional samples, no exact PMREM/GPU parity. Source only, local constant environment, directional HDR spots, rotation and diffuse energy comparison required.

- r188 source comparison: `utils/generateDFGLUT.js` blob 6bd72e6b; `lights_physical_pars_fragment.glsl.js` e241044c and `lights_fragment_begin.glsl.js`. Native process-local 16×16 DFG LUT is independently integrated with 4096 GGX NDF samples per cell, correlated Smith visibility and Schlick-independent scale/bias; f32 storage, slight energy-overshoot normalization and bilinear texel-center lookup. Nonlegacy CPU physical shading uses separately evaluated dielectric/metallic Fdez-Agüera multiscatter, dielectric energy removal from diffuse, Turquin-style direct specular compensation and DFG clearcoat environment response. Legacy rig/tone/energy retained. No upstream embedded LUT bytes, half-float quantized parity, direct diffuse/iridescence full parity, GPU prefilter, or visual verification. Local compare white furnace across roughness/view/metallic and material swatches against r188/Bevy.

- Compared r188 `envmap_physical_pars_fragment.glsl.js` blob d3d349fc (Filament anisotropic bent normal, roughness^4 reflection/normal mix, retro-reflection view direction) and physical direct diffuse `1-F`: nonlegacy CPU shading now uses bent reflection directions only for specular, directional lobe mixing for retro, separate coat direction, and two Schlick basis weights for the dielectric direct diffuse/EON lobe including authored non-unit F90. Legacy path retained; no renderer PMREM, texture mip or iridescence equivalence. DFG initialization remains lazy, first nonlegacy physical shading costs ~1.05M deterministic integration samples, once per process, not paid by simple geometric/basic paths. No cloud test.

- Retained Boolean face partitions prefer deterministic validated ear triangulation (N-2 triangles, no new interior vertex) over center fan (N triangles plus center), retaining every conformed edge, source-face provenance and authored corner attributes. Ear must have reliable positive represented orientation and excludes any other corner inside/on its diagonal; thin/ambiguous rings use the old validated center fan, budget exhaustion errors. Original triangles unchanged; full directed edge/link/volume/self-intersection and source-plane checks still apply. This reduces avoidable cut triangulation/attributes, not proof of arbitrary mesh exactness. Local concave, coplanar and collinear-boundary comparisons pending.

- Native texture footprint APIs: `Texture::lod_from_gradients` scales unwrapped dUV/dx,dUV/dy by authored UV linear transform and actual non-square texel dimensions; derivative ignores translation, wrap discontinuities and flipY sign. `Texture::sample_grad` selects min/mag filter for base levels and explicitly requires mip chain for a mip minFilter, `TextureMipChain::sample_grad` selects existing nearest-level or trilinear sampling. Isotropic footprint only, no anisotropic tap/implicit GPU derivatives. Local check rotated/nonuniform UV scale, seam wrapping, one-texel magnification and minification; CPU integration next. No cloud test.

- CPU orthographic and clipped perspective UV-map minification now uses affine barycentric numerator / reciprocal-W quotient derivatives in true raster pixels, same footprint for opaque alpha prepass and final shade. Nonlegacy ordinary UV maps (base/alpha, PBR scalar/normal/bump/light maps) select authored min/mag and lazy shared mip chain only on actual mip minification. Per render/4-view sheet at most 1024 unique mip-capable maps, 16,777,216 conservative reserved texels (linear RGBA chains); excessive work yields TooLarge, absent explicit/auto mip data at minification rejects rather than silently using mag. Generated-coordinate matcap/toon gradient and vertex displacement retain their prior base sampler. LegacyStudio unchanged. Reference: [OpenGL 4.6 Core §8.14–15](https://registry.khronos.org/OpenGL/specs/gl/glspec46.core.pdf) isotropic derivative/LOD convention, no anisotropic/GPU derivative exactness. Compare UV checker, perspective foreshortening, alpha-cutout and non-square transforms locally; no cloud test.

- CPU mip preparation now caches only actual minified levels 1..n, filtering first level directly from source texels with the same linear-color/premultiply conversion, then reusing the original base for level-0 taps. Exact lower-level texel count reserved against the same 16,777,216 cache budget including NPOT/1D tails; explicit public TextureMipChain remains unchanged. Avoids a full RGBA-f32 duplicate of each base image (e.g. 4096² RGBA-f32 would duplicate 256 MiB; lower levels total ~85.3 MiB), and admits larger base images within decoded texture limits. Those are storage counts, not measured runtime; local compare old explicit chain including odd dimensions, sRGB, premultiply, wrap and trilinear transitions. No cloud test.
