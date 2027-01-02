# Three.js r188 source comparison

Upstream pin: **r188**, commit `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`,
[official source](https://github.com/mrdoob/three.js/tree/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src)
and [MIT license](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/LICENSE),
copyright © 2010–2026 three.js authors. Rust implementation is independently
written, not a bundled JavaScript port. The upstream constructor contracts and
mathematical formulas guide this work. This is a gap ledger, not a claim of
complete parity; Rust f32 precision and owned nodes differ from JS doubles and
shared Object3D references.

## Current foundation status (source written; not local or cloud acceptance)

| Upstream source family | Native status / known boundary |
| --- | --- |
| lights and shader chunks | Owned punctual/area/SH descriptors, IES Type C/projected spots, shadow camera metadata and bounded CPU ray shadow/AO; approximate physical lighting and environment SH projection/rotation. GPU shadow maps/LTC/PMREM and renderer parity gated in #185. |
| cameras | Perspective/orthographic/stereo/array/cube descriptors, matrix/ray/projection; explicit camera CPU raster with homogeneous clipping/perspective interpolation; centered static glTF camera subset. Full camera and GPU behavior partial. |
| math | Vector2/3/4, Matrix2/3/4, Euler/quaternion, bounds/rays/planes/triangles/lines/frusta, SH/ColorManagement/MathUtils; OBB/Capsule/BVH/Octree and HSV/LUT/noise. f32 storage and checked inputs differ from JS; animation interpolants #184. |
| core/runtime | Owned Object3D/path traversal, SceneArena generations, layers, world transforms and ray queries; typed/interleaved/instanced attributes, groups/draw/morph data, events/timers/uniforms. Full JS identity/event semantics, runtime GPU allocation/upload remain partial or gated. |
| geometries | All 21 named core constructor families have source subsets, plus static primitive options, cap/hole/extrusion/tube, convex hull/decal/parametric, modifiers. Exact seam/index/overload parity open; approximate SDF and convex B-rep/planar cuts are not arbitrary exact nonconvex mesh CSG. |
| extras/curves | All ten named core curve classes, arc-length/path/shape/tube foundation and native NURBS curve/surface/volume with rational derivatives. Exact JSON/overload/bevel and remaining addon curves incomplete. |
| objects/scenes | Group/Mesh/TypedMesh/MultiMesh/Instanced/Batched/Line/LineLoop/LineSegments/Points/Sprite/LOD/ClippingGroup and fog/background/environment/override. Partial static CPU rendering/GLB; full line UV/color renderer, clipping/LOD and animation pending. |
| materials/textures | Conventional classes, layered physical descriptors/maps, typed raw/mip/array/cube/volume/depth and compressed/external descriptors. Approximate CPU preview, optional No/Linear/Reinhard/Cineon/ACES/AgX/Neutral display curves, Neutral preview default and LegacyStudio comparison preset. Full shader nodes, PBR shading and GPU resources #185. |
| loaders/assets | Local native loading/cache/manager and partial Three JSON, GLB/caller buffers including static material/morph/instance/UV data, PNG/JPEG options. PNG/JPEG/HDR/TGA/DDS/KTX/EXR/TIFF/PCD/MTL/OBJ/STL/PLY/SVG ordinary subsets and static exporters. Unsupported modes explicit; no external resolver or blanket format conformance. |
| animation / renderer / GPU | Separate gated #184/#185, not modified in this foundation. |

The names above are source declarations/implemented subsets, not an implementation percentage. [API.md](API.md) maps actual crate-root exports; [HANDOFF.md](HANDOFF.md) and individual source inventories identify unfinished work. Following sections are chronological milestones: later source additions supersede earlier historical gaps without claiming compiled or behavioral verification.

Prior fixed-head `c9b847c` acceptance: 27 tests on Linux/Windows/macOS,
Android and iOS target checks, verified procedural models and first-use
Pollen Scout runtime output (0 semantic compile corrections), CI run
[53174799556](https://github.com/Rosa-panda/lutinrs/actions/runs/53174799556).
Subsequent code-only stages are for local validation per maintainer request.

### Owned object families and scene fog

The [r188 objects](https://github.com/mrdoob/three.js/tree/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects) and [scenes](https://github.com/mrdoob/three.js/tree/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes) now map to owned Line, LineLoop, LineSegments, Points, Sprite, Lod/LOD, BatchedMesh, ClippingGroup, Fog and FogExp2. Basic line distance, line/point ray queries, camera-facing sprite quad, LOD thresholds/hysteresis, batch geometry registry and matrix/visibility controls, clipping point classification and fog depth factors are implemented. Batch mesh shares geometry in GLB; clipping disabled or empty exports as an ordinary group. Scene stores background, fog, environment and override-material descriptors. Renderer-specific clipping, camera-dependent sprite/point rasterization, automatic LOD camera update, batch draw submission and additional-object GLB semantics are pending or return explicit unsupported errors. Bone/Skeleton/SkinnedMesh remain animation-stage work.

Static GLB now emits native POINTS and LINES modes for plain single-pixel materials and imports modes 0–3 (line loops/strips expanded to explicit pairs). Colour attributes on points are retained; nonstandard dash widths/point sizes and line vertex colours remain unsupported. Scene background/fog/intensity properties round-trip through namespaced extras. Studio evaluates background, fog, override material and environment intensity; auto-fitted view depth is relative to the front of the scene, not a physical camera near plane. Environment textures and scene rotations in GLB remain explicit unsupported. No code-only milestone has been cloud-tested.

### Local-only asset loading

Loader, LoadingManager, Cache, FileLoader, GLTFLoader and addon OBJLoader/STLLoader now have Rust owned-buffer implementations, no automatic filesystem/network I/O. Loading progress and terminal callbacks operate on explicit per-manager tickets; Cache retains validated owned shared bytes. FileLoader means caller-supplied byte data, GLTFLoader uses the embedded GLB parser; OBJ supports triangulated geometry (positive and relative negative indices, normals, UVs), STL supports binary facets. External resources, OBJ materials/smoothing/n-gons and ASCII STL are explicitly outside current subset. Addon loaders and platform asynchronous transport/decoding remain separate parity targets.

### Runtime values, helper geometry, and remaining light foundation

The r188 core EventDispatcher, Timer, Clock, Uniform, UniformsGroup have Rust semantics for synchronous events, injected monotonic frame time, monotonic real time, owned parameter data and revision counters. CubeDepthTexture and TextureSource are represented with bounded owned depth face data. Typed integer/float attribute aliases including IEEE binary16 and a distinct clamped byte type, and InstancedBufferGeometry provide CPU storage semantics. Renderer buffer allocation, uniform layout, binding and comparison samplers are later stages. Helpers produce real owned line geometry (axes, rectangular and polar grids, box, plane, camera, arrow, light direction/radius/cone and an additional sphere helper). SkeletonHelper requires animation stage. RectAreaLight has a bounded midpoint quadrature diffuse irradiance evaluation, LightProbe evaluates convolved SH irradiance; both are detached descriptors until scene renderer integration. LightShadow has validated camera/map/bias parameters and view-projection; actual shadow map rasterization is separate. No environment filtering or renderer parity is claimed.

The auto-fit CPU studio now rasterizes bounded thick/dashed lines and screen-space points with depth/transparent blending, and draws camera-facing textured sprite quads using the existing triangle path. This is a portable static preview, not exact Three.js GPU rasterization; line joins, per-vertex line colors, point texture sprites, advanced material modes, renderer clipping and perspective size attenuation remain pending. RenderTarget/RenderTarget3D/ArrayRenderTarget/CubeRenderTarget implement bounded CPU data attachments, resize and viewport/scissor descriptors; stencil/MSAA return explicit unsupported because no GPU backend is attached.

Core DataUtils (binary16 conversion), ShapeUtils (area/winding/validated hole triangulation), ImageUtils raw pixel conversions, TextureUtils bounded storage/fit math and LoaderUtils local byte/key parsing now exist. Browser canvas, image codecs, network URLs and platform I/O are not implemented inside this crate.

## Source export accounting

[Core/WebGL/WebGPU and package export ledger](THREE_R188_EXPORTS.md) maps names and paths to partial/pending Rust status; [TSL/Nodes leaf inventory](THREE_R188_TSL_EXPORTS.md) enumerates exact pinned source symbols, all renderer-stage pending. Addons are separate, not core-completion metrics. No cloud test of expanded source was requested.

The [Addons source leaf manifest](THREE_R188_ADDONS_EXPORTS.md) records 251 entrypoint routes (220 ordinary graphics/model/asset/tool leaves expanded, 31 platform adapters not expanded), 317 unique ordinary leaf names and 262 top-level ordinary names; **all unlisted Rust behaviors are pending**, not covered percentages. Named basic GLTF/OBJ/STL loaders, RoundedBox geometry and some analogous mathematical/modeling features are only partial matches.

Local embedded Three JSON specializations: BufferGeometryLoader retains typed numeric arrays, index, groups/morph/draw ranges (strict excludes interleaved/external descriptors); MaterialLoader reads a limited explicit conventional material data subset; ObjectLoader resolves embedded geometry/material UUIDs and Mesh/Group/Scene transforms without external assets. No parameterized constructor/texture/skin/animation JSON or generalized scene deserialization claim.

Core local image/texture loaders now accept caller-specified raw pixel layout; ImageBitmapLoader is an owned Rust raw-image alias, not DOM bitmap loading. Texture/DataTexture/CubeTexture/CompressedTexture loader families validate explicit local byte lengths and face/mip layout. No implicit image codec, texture decompression or image download.

Explicit-camera CPU triangle rendering now includes perspective/orthographic homogeneous six-plane clipping, depth test, reciprocal-W corrected world-position/normals/UVs, view-dependent shading, camera-space fog and transparent fragment sorting. This code-only path takes an explicit world-space CameraNode and currently rejects nontriangle objects; camera-layer filtering, automatic LOD updates, area/SH lights, shadow maps and exact GPU parity remain pending.

### Mesh-to-field constructive operations

`Sdf::closed_mesh` accepts topology-checked finite triangular closed surfaces with consistent winding, nonzero volume and explicit user validity responsibility for self-intersections/shell overlap. Original f64 point-to-triangle distance and signed solid-angle winding yield approximate signed samples, with work weighted by triangle count before voxel meshing. The existing union/intersection/difference (cut color)/smooth union and shared-edge mesher then work on this field. Output depends on grid resolution and does not preserve exact triangulation, seams, tangencies, narrow structures or original material groups; arbitrary exact watertight Boolean remains a separate algorithm. Reference: [Manifold design](https://github.com/elalish/manifold/wiki/Manifold-Library), no source copied or exact guarantee.

Geometric CPU shadow visibility now uses a bounded median-split TriangleBvh, obeying explicit punctual cast-shadow and object receiver/caster flags. Optional deterministic cosine-weighted local ray ambient occlusion affects environment illumination. Existing soft contact shadow remains a compositional effect, not physical occlusion. Alpha-masked/transparent caster semantics fail explicitly; no soft area-light shadow, GPU shadow map, or visual parity claim. BVH also exposes independent nearest and any-hit triangle queries with work limits.

Shadow/AO ray traversal uses an explicit per-render aggregate node/triangle operation budget (60 million), plus per-ray cap; exhaustion returns TooLarge instead of silently ignoring occlusion.

Additional r188 math operations are implemented in value-oriented Rust: box setters/ranges/union/intersection/plane and triangle SAT, sphere fitting/expansion/affine conservative bound, plane transforms/intersections, ray/segment closest approach, triangle barycentric interpolation/closest point, spherical/cylindrical controls, SH combination and irradiance, quaternion mutation, color conversion/HSL/arithmetic. No method-for-method exact floating-point or string color parser parity is claimed.

Vector2/3/4 typed value/mut methods now cover component indexing/arrays, scalar/vector arithmetic, clamp/round/length/manhattan/angle, projections/reflections, coordinate constructors, quaternion/Euler/normal and camera transform operations, seeded random and checked axis-angle extraction. Matrix2/3/4 methods include basis, UV transform, translation/scale/rotation/shear and affine determinant; OrderedEuler stores explicit order without breaking original XYZ Euler struct-literal consumers. Source references are the pinned r188 individual math classes, with Rust explicit-error/operator conventions. No cloud compilation/testing performed.

Owned scene hierarchy now provides world/local transforms, position/quaternion/scale/direction, path lookup, checked insert/detach and world-affine-preserving reparent with index-path shift adjustment. Explicit Object3D rotation/translation/look-at operations distinguish parent-axis from true world-axis semantics; manual matrices remain separately retained. LOD metadata-coupled child editing uses its object API, not an arbitrary mutable reparent. Owned graph avoids Rc cycles and implicit parent pointer mutation.

Typed BufferGeometryData now exposes attribute/index/group/draw-range editing, bounds and morph target bounds, checked transactional affine transforms (position/normal/tangent channels), centered/translated/scaled/rotated geometry, area-weighted normals and tangent basis. Unknown primitive topology remains caller responsibility: triangle-specific methods require triangle index cardinality, and typed operations reject unrepresentable writes instead of changing scalar storage. Morph bounds cover individual authored targets, not arbitrary combinations of independent weights.

Texture CPU utilities now include cube/equirect directional lookup and explicit generated linear 2D mip chains with proportional odd-dimension bins plus all six base/mipmap filter selections at caller-provided LOD. This is not derivative-selected GPU minification, cube seam filtering, HDR codec or a PMREM implementation.

Authored Scene.environment cube/equirectangular textures now produce actual directional diffuse and roughness-dependent reflected/clearcoat map sampling in both CPU camera paths, with scene environment rotation and explicit format/mapping checks. Five-sample lobe approximation is not exact PMREM/Bevy/Three physically based parity; GLB texture resource embedding and seam-aware prefilter remain pending.

RectAreaLight and LightProbe now convert into owned scene nodes and evaluate CPU illumination: finite 2×2 emitter quadrature with ray visibility and SH-convolved diffuse irradiance. Namespaced GLB extras retain area dimensions/SH coefficients; no external glTF standard area/probe representation. Directional/spot/point LightShadow descriptors provide camera projection/update semantics independently of the CPU ray path. LTC/GPU shadow atlas, IES and projector resources remain renderer-stage requirements.

[Individual math method source ledger](THREE_R188_MATH_METHODS.md) records direct methods and native equivalents/remaining gaps, rather than counting a class name as complete.

Color named CSS sRGB keyword table (148 standard names/aliases), #RGB/#RRGGBB and opaque alpha hex, rgb/rgba and hsl/hsla numeric/percentage parser and conversion back to CSS rgb are now available. Nonopaque colors are explicitly rejected because Color has no alpha channel (material opacity is separate); CSS variables/color() syntax remains outside this parser.

Native bounded PNG RGB/RGBA8 non-interlaced texture codec (RGBA encoder and RGB/RGBA decoder) with stored/fixed/dynamic DEFLATE canonical tables, CRC/Adler/length validation and scanline filters 0–4. Original implementation against standard format references; no browser ImageBitmap or arbitrary image codec, ICC transform, palette/grayscale/interlacing support. No cloud compile/test.

GLB native embedded baseColorTexture uses standard PNG bufferView/image/texture/sampler, shared texture identities, sRGB RGBA8 normalized export, row orientation preservation and checked import into shared Arc textures. Texture transforms, nonzero UV sets, advanced map packing/normal/emissive/metallic maps, external URI/JPEG/KTX remain explicitly unsupported. No arbitrary PNG profile/interlace or exact float texture round-trip claim; export quantizes to RGBA8.

ColorSpace explicitly supports NoColorSpace for data channels (no transfer/gamut conversion). Texture UV matrix and wrapped coordinate query are exposed; sampled interpolation retains wrap-seam behavior.

GLB core PBR texture slots now support embedded normal, occlusion, emissive and metallicRoughness maps. Separate roughness-G/metalness-B images are packed into one standardized data texture when identical layout/sampling semantics permit; missing channels are 1. Shared textures preserve role-specific color interpretation (sRGB vs raw). Non-unit normal scale/AO strength, mismatched texture layouts, UV transform extensions and advanced maps remain explicit gaps.

Both CPU triangle camera paths now sample standard roughness(G), metallic(B), occlusion(R on indirect environment), emissive(RGB) and tangent-space normal maps. Tangent basis derives from triangle world positions+UV and rejects degenerate UV normal mapping. Base/alpha texture handling and alpha cutoff remain active. This is a finite CPU PBR subset; multiple UV channels, MikkTSpace shared tangent generation, material texture transform parity and advanced physical extensions are pending.

Static glTF accessor support now includes normalized unsigned vertex color/UV, signed normalized scalar decode for valid consumers, and sparse overlays with optional zero base, tightly packed sparse indices/values, alignment, sorted unique bounds and checked access. VEC4 vertex color accepted only if alpha is uniformly 1 in the legacy RGB mesh representation. Quantized position/normal extensions and nonopaque vertex alpha still explicitly unsupported.

Triangle strip/fan glTF primitive modes 5 and 6 now expand into winding-consistent indexed triangles (repeated-index strip degeneracies omitted), in addition to triangles/list and native line/point modes. Triangle attributes are retained.

Static GLB material data now retains validated scalar KHR ior, transmission, volume, sheen, specular, iridescence, anisotropy and dispersion parameters, plus existing clearcoat/unlit/emissive strength. Separate Three sheen intensity/color round-trips via namespaced extras while standard sheenColorFactor preserves combined effect. Associated extension-specific texture maps and advanced CPU physical scattering remain pending; the CPU studio returns unsupported instead of silently rendering transmission/iridescence as ordinary metallic shading.

Scalar material extension field contracts were also checked against published Khronos glTF extension READMEs for ior/transmission/volume/sheen/specular/iridescence/anisotropy/dispersion.

Extrusion now supports explicit axial steps, signed convex bevel offset, multi-shape merge and open generic Curve3 sweep with transported cross-section frames, cap tangent orientation and recomputed normals. Beveled holes/concave bevels, closed swept section and arbitrary path self-intersection remain explicit gaps. Default behavior stays compatible with original single-step inset bevel subset.

Static typed material-group adapter converts draw-range/group intersection into ordinary material-specific mesh children, compacts only used vertices and preserves index order within each group. It rejects unsupported legacy channels, morphs and partial triangle cuts. Gaps in authored groups render no child, and GPU true multi-draw remains separate.

### Named multi-primitive game assets

MultiMesh represents one named owned node with a single glTF mesh containing multiple independent material primitives. Export/import preserve material names, POSITION/NORMAL, authored enabled COLOR_0 and UV data. `MultiMesh::pack_group(&group, bake_root)` bakes mesh child affine transforms (inverse-transpose normals, mirrored index winding) and optionally the root into raw coordinates, preserving primitive material identity; ordinary Group hierarchical export remains unchanged. Nontriangle/LOD/clipping/light/camera and incompatible per-child metadata are explicit packing errors. CPU studio and ray queries process multis by primitive; ray hits report primitive_id. Original `packed_assets` example produces `pose_a`/`pose_b` tree mesh nodes with bark/leaf/tint/glow materials and a floor-aligned animal. No Worldbase changes or cloud execution; local acceptance should inspect the GLB JSON named nodes/modes and raw foot Y coordinates.

TypedMesh adds static BufferGeometryData scene export with shared standard POSITION/NORMAL/TANGENT/TEXCOORD_0..2/COLOR_0 and custom underscore attributes, per-group indexed triangle primitives and draw range. Decoded typed values are exported as f32 (rather than pretending raw normalized integer encoding is preserved); unsupported channels/morphs/flat shading are explicit. Preview/raycast can use the exact legacy material-group conversion only when channels permit, otherwise return unsupported.

Static GLB import detects TANGENT, extra UV sets, VEC4 COLOR_0 and custom standard-valid vertex channels and preserves decoded data in TypedMesh. Compatible multi-primitive layouts combine into one typed mesh with material groups; incompatible layouts retain separate child primitives. JOINTS/WEIGHTS, morph data and unsupported quantization remain separately gated.

TypedMesh legacy preview is explicitly derived from the untouched authoritative channels: UV0 and computed tangent basis are used, extra UV/custom/tangent streams stay in the original data/export, and opaque VEC4 color can reduce to RGB; nonopaque alpha returns unsupported. UV channel names match r188 uv/uv1/uv2/uv3.

Curve/path coverage extended: Catmull–Rom centripetal/chordal/uniform tension modes, arc-length tangent lookup and reusable transported FrenetFrames with closed seam twist, CurvePath auto-close sample behavior and ShapePath no-hole option, planar relative/absolute elliptical arcs and spline_thru. These are original bounded implementations, with no automatic Three.js mutable curve cache or all exotic path edge cases claim.

ClippingGroup static CPU collection now clips actual world-space triangles and line/point segments against transformed local planes, interpolates vertex attributes at intersections, supports positive-halfspace intersection or union (disjoint residual partition), and preserves dashed coordinates. Bounds on planes/triangles/lines apply. Sprite clipping, unclipped shadow-only geometry when clipShadows=false and standard GLB clip groups remain explicit unsupported.

Scene background now accepts a caller-owned 2D image or directional cube/equirect texture, with intensity, rotation, approximate blur, perspective world ray directions (orthographic constant sky ray), and actual pixel sampling in both CPU paths. Solid color fallback and contact grounding remain. Nonstandard GLB background/environment resource embedding is still explicit unsupported.

Explicit-camera CPU rendering now includes actual line/point homogeneous segment clipping and perspective-correct dash parameter/depth, screen-space size attenuation and camera-facing sprite triangles. Both scene and light collection use the explicit camera layer mask; LOD auto-update derives authored thresholds/hysteresis from camera distance without mutating the scene. Auto-fit previews retain default-layer/authored-level behavior. GPU point sprite/line cap raster parity remains separate.

Standard glTF textureInfo texCoord 0–3 and KHR_texture_transform export/import now preserve explicit UV channel and affine texture matrix. Native texture matrix_auto_update/manual matrix supports imported transforms directly; glTF export decomposes only representable rotation/scale/offset (unrepresentable shear errors). Typed meshes retain the required UV streams; legacy mesh requires channel 0. Metallic/roughness packing requires matching UV/channel transform. No silent UV channel remapping.

Legacy preview can derive a single uniformly selected nonzero UV stream from TypedMesh without changing authoritative UV channels or texture metadata; different simultaneously sampled UV channels return explicit unsupported. Ordinary legacy Mesh rejects nonzero channels rather than silently sampling UV0.

Legacy BufferGeometry gains affine transform/translate/rotate/scale/center, bounding sphere, normal normalization, corner expansion retaining attributes, and exact typed-data adapter. Scene world bounds traverse owned hierarchy, multi/typed meshes, instances/batches, lines/points and conservative billboards; visibility option and precision/budget checks distinguish actual-position vs transformed-box bounds. Cameras/lights contribute no geometry.

Remaining ordinary math conveniences include Box3 from packed/typed arrays and scene paths, finite segment–segment closest points, plane component setters, quaternion multiply/slerp+deterministic uniform S³ random, and SH basis/array packing. Instanced and batched coarse scene bounds reuse local boxes rather than rescanning geometry for each instance.

Static GLB extension texture slots now retain embedded clearcoat/roughness/normal, transmission, thickness, sheen RGB+roughness, specular intensity/color, iridescence/thickness and anisotropy maps, with sRGB/data role, UV channel and texture-transform info. Associated extension emitted when any slot exists; unsupported non-unit clearcoat normal scale remains explicit. Advanced CPU physical scattering/texture evaluation is still outside the current preview shader, not silently substituted.

CPU physical subset now evaluates authored dielectric IOR, specular intensity/color and their texture factors, clearcoat intensity/roughness/normal maps with separate coat normal, normal scale, AO intensity. The base Schlick term uses IOR-derived F0 and specular factor; default IOR retains old 0.04. Other advanced physical scattering (transmission, sheen, film iridescence, anisotropy, dispersion) still explicitly unsupported in CPU preview rather than approximated without design.

GLB normalTexture/clearcoatNormalTexture scalar scale and AO strength now round-trip and feed CPU preview. The local Three MaterialLoader also reads validated physical scalar/color parameters and vector normal scales (nonuniform scales remain valid native data but cannot be losslessly expressed as scalar glTF normal texture scale).

Static local .gltf JSON now imports explicitly supplied per-index buffers (multi-buffer views), or strict embedded Base64 data buffers/PNG images; it never opens URIs or paths. Export returns JSON document plus separate BIN bytes with an explicit caller filename, while GLB behavior remains. GLTFLoader automatically distinguishes GLB vs self-contained JSON and offers caller-buffer method. External images, resource retrieval and advanced animated formats remain separate.

Addon familiar GLTFExporter API now returns binary GLB or JSON+BIN with only-visible and checked TRS/texture-size options; ordinary OBJExporter and STLExporter produce local text/binary assets (OBJ names/UV/normals and explicit vertex-color extension; STL geometry only by format). These use authored geometry and named mesh pack, never open/write paths implicitly. Fine-grained exporter options/format-specific material sidecars and browser transport remain pending.

Core local ImageLoader, TextureLoader, DataTextureLoader and CubeTextureLoader expose checked PNG decoding paths alongside caller-supplied raw data, and PngImageLoader supports independent local image decode. Layout/format/cubeface checks happen before returning textures. No external asset I/O.

BufferAttribute packed/normalized scalar convenience access/set tuple/copyAt/raw set and transactional Matrix3/4/normal/direction transforms implemented with f64 intermediate values and checked scalar conversion. Interleaved views expose component methods and transform a packed copy back into the specific field without touching neighboring fields. Renderer GPU methods remain separate.

Numeric 2–4 component transform loop uses fixed stack tuples/transactional destination buffer rather than allocating a temporary vector per item; larger generic copyAt tuple remains bounded.

Addon PLYLoader/PLYExporter implement bounded local PLY1.0 ASCII/binary LE/BE vertex/triangular indexed faces, optional complete normals/UV/RGB and opaque alpha validation, sRGB transfer and exact payload consumption. Export returns bytes with caller-selected format. Point clouds, n-gon faces, unknown/custom geometry and nonopaque vertex alpha are explicit format gaps rather than ignored data.

[Ordinary core class method ledger](THREE_R188_CORE_METHODS.md) expands direct source methods for Object3D, BufferGeometry/attribute/interleaved storage, scene objects, cameras, Texture/Source, Material and curve/path families. Identified Rust equivalents are partial by default; unmatched methods remain explicit handoff work.

Optional SceneArena offers stable generational NodeId, explicit owned parent/child hierarchy, cycle/depth/node budget checks, reparent with optional world affine preservation, traversal by stable name/identity and subtree invalidation/slot retirement. Legacy Scene/Group remains supported; structured LOD metadata stays in its value-tree object API. Conversion of a mesh with children uses the documented legacy transform wrapper; named leaf meshes are unchanged. No shared mutable pointer graph.

Raycaster now exposes intersect_object/intersect_objects recursive choice, material front/back/double side semantics, and camera-frame-aware sprite billboard intersection with UV and duplicate diagonal suppression. Camera frame is captured by set_from_camera and cleared by manual ray set; line/point/mesh/typed/group queries retain near/far/layers/primitive identity.

### Instance matrix and color authoring

`InstancedMesh` exposes bounded count, matrix and linear RGB getters/setters, and local bounds. CPU preview multiplies authored instance RGB by material base color; GLB export shares geometry accessors across colored material variants. It expands instances into ordinary nodes rather than requiring `EXT_mesh_gpu_instancing`; import retains node visuals but does not automatically regroup into an InstancedMesh. This is implementation source awaiting local validation.

### Sheen CPU material path

CPU PBR now admits sheen, sheen color and sheen roughness maps (RGB / alpha respectively), uses a Charlie microfacet distribution with Neubelt visibility for direct lighting, and a bounded hemisphere quadrature for approximate indirect energy compensation. The r188 reference is [`lights_physical_pars_fragment.glsl.js`](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/renderers/shaders/ShaderChunk/lights_physical_pars_fragment.glsl.js). This is not a GPU LUT match; zero-sheen materials do not run the integral. Transmission, anisotropy and iridescence remain explicit CPU gaps. No cloud verification.

### Primitive material groups

`BoxGeometry::try_new_grouped` exposes the six r188 face material slots in source order; `CylinderGeometry::try_new_grouped` provides side/top/bottom slots and retains missing-cap slot identity. The adapters preserve existing f32 vertex/index values and validate contiguous geometry partition. The one-quad box and prior cylinder constructor retain their existing limitations. No compilation/testing in this stage. The crate-specific workflow now triggers only via PR (rather than duplicate PR and draft-branch pushes), leaving root workflows unchanged.

### Typed CPU mesh UV/color channels

The fitted and explicit-camera CPU paths read typed static material groups/ranges directly. UV0–3 are interpolated independently through triangle clipping and projection; texture sampling selects each map's authored channel; geometric normal-map tangent basis is derived independently per used UV channel. COLOR_0 VEC4 alpha is interpolated when vertex colors are enabled and participates in existing material alpha-test/blending. Original typed vertices/indices remain unchanged; shader/custom attributes, authored tangent interpolation and morph preview are not implemented. This no longer requires the older `to_group` legacy adapter for rasterization. Source-only, awaiting local verification.

### Direct typed ray queries

Raycaster now reads typed static positions, normals, UV0 and UV1 directly with material group/draw range identity; `Intersection` retains original face index and authored primitive group index. It does not clone or sample material textures, so independent UV channel textures no longer break a static geometric pick. Morph target deformation remains unsupported. Source-only, not cloud tested.

### Math and typed vertex adapters

Checked `from_buffer_attribute`/mutable setters are shared by Vector2/3/4, Quaternion, and Color. Added RGB color-space copy/conversion and interpolation helpers, Euler/OrderedEuler arrays and vector setters, checked flat-slice quaternion multiply/slerp, and typed barycentric interpolation. Matches the relevant r188 public conventions in a native bounded API; no aliasing into caller slices. Not compiled/tested in cloud.

### Static morph deformation

Typed geometries expose bounded morph target count and `bake_morphs(weights)` for relative or absolute inputs; position and authored custom components accumulate in promoted precision, normals/tangents normalize, tangent sign retained. `TypedMesh` stores static influences and CPU raster/raycast/legacy derived preview use baked values. No animation track/mixer is introduced in #182. Current-pose scene bounds use baked values; glTF morph import/export remains to be extended. Unverified code-only stage.

Grouped primitive options now also admit subdivided boxes and angle-limited cylinders, preserving legacy generated vertices/indices and checked cap partition sizes; partial angle cylinders intentionally do not generate an extra wall across the angular cut.

### Static glTF morph targets

Native typed static morphs now export FLOAT VEC3 POSITION/NORMAL/TANGENT delta accessors with POSITION bounds and mesh weights. Absolute targets convert to deltas; tangent handedness changes and nonstandard morph semantics are rejected. Import supports sparse/dense delta accessors, zero-fills missing semantics per target and preserves node weights overriding mesh weights. Matching primitive layouts merge into one typed multi-group mesh; incompatible layouts retain separate groups. No animation channels, skinning or named target dictionaries yet. Source-only; not compiled/tested in cloud.

`TypedMesh` now also supports checked unique morph target names, name→index lookup and named weight setters. glTF `extras.targetNames` round-trips these names; absent names default to index strings. Invalid or duplicate names are explicitly rejected. No animated sampling or binding in #182.

### Generated array, volume and cube mipmaps

Decoded 2D, array, volume and cube textures now produce bounded explicit RGB/alpha linear-domain mip chains. Odd-sized buckets preserve texel coverage; array layers/cubemap faces stay independent while volume depth is downsampled. Explicit LOD sampling supports all six filters with layer or volume coordinates and cube directions. Cube cross-face filtering and GPU derivatives/PMREM remain unsupported. Source-only, not cloud validated.

### Anisotropic direct CPU PBR

The studio now consumes scalar anisotropy strength/rotation and anisotropy-map RG direction/B strength, derives a UV tangent frame, and uses directional anisotropic GGX with correlated Smith visibility following r188 physical conventions (`lights_physical_pars_fragment.glsl.js`, `lights_physical_fragment.glsl.js`). Zero strength retains earlier isotropic path; absent/degenerate required UV basis errors rather than inventing orientation. Indirect environment specular remains the existing isotropic approximation; authored tangent interpolation, GPU parity, transmission and iridescence are separate. Not cloud tested.

### Authored tangents in typed CPU preview

VEC4 tangent streams are now read from typed static/morphed geometry, transformed as directions with mirrored handedness correction, interpolated through clipping/perspective rasterization, and orthonormalized against interpolated normals for UV0 normal/clearcoat/anisotropy. Additional channels retain independent geometric UV derivative basis. Absent tangents fall back to existing derivative behavior; invalid tangent sign/degenerate basis is explicit. Source only.

### Convex B-rep clipping and Boolean subset

In addition to the approximate SDF grid field, `ConvexSolid` now admits exact-position-welded closed outward convex triangulations after adjacency, vertex links, manifold and convex supporting-plane validation. Its bounded f64 half-space clipping caches one crossing per undirected edge and derives the outward cap from the oriented unmatched boundary cycle. `intersection` clips by supporting planes, `difference_pieces` returns separate convex partitions (not fused mesh). `ConvexFaceStyle` specifies cut material index and linear color; `ConvexMesh` emits flat-face normals and typed material groups and checks emitted f32 topology. Precision/degenerate/work limits explicitly error; tolerance-based, not exact arithmetic or arbitrary concave CSG. References Manifold design wiki and VTK closed-surface clipping. No cloud compilation/test.

### Explicit local glTF image resources

`import_gltf_json_with_resources` / `GLTFLoader::parse_json_with_resources` accepts indexed caller-supplied PNG bytes or validated decoded TextureImage resources alongside local buffer slices. Embedded PNG handling remains; caller-decoded formats use the typed image contract. No implicit URI/filesystem/network access and no claim of native JPEG decoder. Resource counts and image memory are bounded; missing external resources report errors. Source-only.

GLB input also accepts explicit `import_glb_with_images` / `GLTFLoader::parse_glb_with_images` indexed overrides for host-predecoded resources while validating the binary container normally.

### KHR_mesh_quantization static import

Static triangle positions, UVs, normals/tangents and signed morph deltas admit spec-allowed BYTE/SHORT normalized/unscaled integer forms when `KHR_mesh_quantization` is required, with checked vertex alignment. Existing transform and KHR_texture_transform supply dequantization; decoded normals/tangents are normalized for lighting and stored as f32, so this is not integer-storage round-trip or exact pre-normalized morph math. GLB export writes FLOAT. Validated custom semantics, skins/animation and compression are distinct; no cloud compile/test.

Quantized TEXCOORD morph targets remain explicitly unsupported by the existing glTF static morph subset; the underlying native typed geometry can author custom morph components.

### Camera local/world ray parity

Perspective rays now honor authored manual matrix eye position; orthographic rays originate at the camera plane z=0 as in r188 (not near clipping plane). Both clip spaces/reverse depth use actual projection and inverse. Added camera local or parent-world direction, perspective view bounds, and Raycaster nested scene-camera path resolution. Stereo eye offsets honor manual camera matrices. Manual-matrix look-at explicitly errors rather than silently modifying ignored TRS. Source-only.

### Regular-solid linear detail

Tetrahedron/Octahedron/Icosahedron/Dodecahedron gain `with_three_detail(radius,detail)` to use r188's detail+1 edge steps (linear grid subdivision) via the existing checked PolyhedronGeometry. Base points and triangle winding are welded from the authored regular hull, preserving shared edge positions and seam-adjusted UVs. Historic `new/try_new` recursive four-way subdivision remains for compatibility; exact original Three.js face order and parameter defaults are not asserted. No cloud tests.

### Iridescent thin-film CPU approximation

CPU physical materials now consume iridescence factor/IOR/thickness bounds plus R factor and G thickness textures. An air/film/effective dielectric substrate uses three wavelength thin-film interference with s/p Fresnel amplitudes, mixes direct/environment terms by authored strength, and disables the film at zero thickness. r188 material map convention is retained; this is **not** Three.js CIE spectral integration/multiscattering or physical complex-IOR metal parity. Transmission/dispersion remain unsupported in CPU. Source-only, no validation.

### Matcap and authored toon gradients

CPU MeshMatcapMaterial projects interpolated normals into the view-facing matcap disk with the r188 0.495 inset, supports authored decoded matcap textures and fallback gray gradient. MeshToonMaterial now samples authored gradient maps at dot-light normal coordinates; no-map fallback retains the existing discrete step API instead of claiming derivative-based shader smoothing. Source-only, no visual/compile/test check.

### Native Three JSON scene records

ObjectLoader now retains typed BufferGeometry, material groups/arrays and static morph data; parses bounded constructor records for Box/Plane/Sphere/Circle/Ring/Cylinder/Cone/Torus/Capsule, four regular solids, TorusKnot, Lathe and Polyhedron using the available checked constructors, not JS byte-exact tessellation. Supports ordinary Mesh/Group/Scene/Object3D, camera, light/target UUID resolution, sprite, line/point subsets and basic fog; explicit unsupported records remain. MaterialLoader/ObjectLoader accept caller-preconfigured Texture resources by UUID without URI access; conventional material flags, blend/depth/stencil descriptors, depth/distance/shadow classes parsed. Texture image/sampler reconstruction, general JSON userData, animation/skin and arbitrary custom/shader resources remain incomplete. Source-only, not compiled/tested.

Native MaterialLoader also parses ShaderMaterial/RawShaderMaterial as inert shader-source/defines/typed uniform descriptions with bounded strings and arrays and caller-provided texture UUIDs. No shader execution, GLSL compiler, node material graph or renderer is provided by this path; invalid/unrecognized uniform shapes return errors. No cloud test.

### Native Three JSON static output

`export_three_json` / `Scene::to_three_json` serialize ordinary static object records and local BufferGeometry/material records, with deterministic record UUIDs, owned matrices and typed attributes/groups/morph weights and names. Single multi-primitive meshes are combined only for compatible layouts. InstancedMesh expands into ordinary shared-geometry meshes with per-instance color material variants; directional/spot targets become synthetic identity groups with target objects. Cameras, ordinary lights and fog, lines/points and sprites are represented. No advanced scene texture state, arbitrary backend variants or shader execution; unsupported resource semantics error. Native material hex color quantizes values; source-only, not cloud compiled/tested.

Native typed geometry records preserve accepted raw integer/f32/f64 scalar types, normalization, indices, groups, morph and draw range. Float16 and unsupported usage/name mismatches explicitly error. Ordinary material JSON records cover modeled descriptors and scalar physical fields; shader/texture/clipping-plane export is deliberately unsupported (import supports inert caller-owned descriptors). Per-record and whole-document JSON memory/value caps are checked. Native JSON colors are sRGB hex-quantized, not exact linear float round-trip.

### Local Radiance HDR codec

New `HDRLoader` / `RGBELoader` alias parses local Radiance RGBE bytes with header/size checks, modern channel RLE and bounded legacy repeated-pixel encoding. Handles either signed scanline axis order and normalizes to canonical top-left F32 RGBA linear radiance. `parse_environment` configures equirectangular sampling. Does not apply exposure/gamma metadata; only FORMAT=32-bit_rle_rgbe, no XYZE/EXR/JPEG or half-float output. Source-only, no cloud tests.

### Expanded PNG sample types and Adam7

The native PNG decoder accepts legal grayscale/indexed/RGB/gray-alpha/RGBA bit-depth combinations, palette and tRNS, reconstructs Adam7 passes with per-pass scanline filters, expands low-bit grayscale/indexed pixels and retains 16-bit U16 precision. Existing RGBA8 encoder is unchanged. Chunk/CRC/zlib/data/memory bounds remain; unsupported ICC color-profile conversion still errors. Source-only, no cloud tests.

### Local TGA codec

`TGALoader` decodes raw/RLE 24/32-bit truecolor, 8-bit grayscale and indexed 8/16-bit palette entries, converts BGR(A), handles origin directions and declared alpha, validates bounded palette/packets and v2 footer extension/developer metadata. Output top-left RGBA8; caller may choose texture color space. Unsupported interleaving, premultiplied alpha, other bit depths/profiles return explicit errors. No cloud tests.

### CPU BC block decoding

CompressedMip::decode_bc decodes bounded unsigned BC1/2/3/4/5 blocks, including optional BC1 transparent mode, explicit/interpolated alpha, red/RG channels and edge crop. Texture::decode_bc_mip explicitly chooses image/array/volume/cube interpretation, preserving caller texture state and marking BC*-SRGB color space where encoded. No invented BC5 normal Z, signed BC4/5, BC6H/BC7, ETC/ASTC, implicit GPU mip uploads or exact decoder hardware rounding parity. Source-only.

### BatchedMesh per-instance authoring

BatchedMesh adds stable geometry slot replacement under total vertex/index capacity, count/free-buffer queries, matrix/visibility/geometry/color getters and bounded affine setters, local instance bounds. Linear RGB instance factors flow through CPU and derived Group; GLB shares geometry/accessors across colored material descriptors. Native instance GPU multi-draw sorting/culling and exact batch import regrouping remain renderer/local work. No cloud tests.

Native JSON output also expands BatchedMesh to ordinary shared-geometry/material records with its per-instance linear RGB variants; array instance IDs are not preserved as BatchedMesh on import.

### Local DDS compressed texture resources

`DDSLoader` supports legacy DXT1/3/5, ATI1/ATI2 and DX10 explicit unsigned BC1–5 including SRGB suffixes, 2D, complete six-face cube and DX10 2D arrays. Repackages face-major disk mip chains into per-level layer-major compressed data with exact sizes/metadata/byte bounds; `DdsData::decode_mip` or `DdsTexture::decode_mip` invokes the independent CPU BC subset when requested. Cube arrays, signed/typeless BC, premultiplied/custom alpha and uncompressed/volume DDS remain unsupported; alpha hint is not rewritten. No automatic GPU resource. Source-only, not cloud tested.

### Extrusion bevels on checked contours with holes

ExtrudeGeometry's miter offset now handles simple concave outer contours and clockwise holes (material-left winding), validates each distinct sampled offset for preserved vertices, winding, forward edges, self-crossing and disjoint contained holes under an explicit work cap, and triangulates the actual offset cap rather than reusing original concave diagonals. Bevel path sweeps/topology-changing offsets and full swept-volume self-intersection proof are not part of this subset; invalid/collapsed contours error. Source-only, no cloud test.

`ExtrudeGeometry::try_new_grouped` and `try_from_shapes_grouped` now expose cap material slot 0 and side/bevel slot 1 (per authored shape), retaining generated numeric geometry and index order. Multi-shape overlap is not fused; resource/geometry validity bounds remain.

### Direct planar shape caps and per-shape material groups

ShapeGeometry now shares bounded contour/hole preparation and ear triangulation directly with ExtrudeGeometry instead of constructing and discarding the bottom cap, all side triangles, normals and topology bookkeeping. First-use output vertex/index order retained; per-shape ranges convert to typed material groups. Total sampled contour count capped before quadratic crossing checks. No runtime benchmark or compile/test invoked.

### Static SVG modeling import

`SVGLoader::parse_path_data` accepts all M/L/H/V/C/S/Q/T/A/Z absolute/relative and repeated SVG path groups with checked compact numerics, reflected controls, bounded endpoint-correct elliptical arc conversion to ≤45° cubic segments (not exact analytic ellipse). `SVGLoader::parse` reads a strict local XML-shaped subset of svg/g/path/rect (including rounded), circle/ellipse, line/polygon/polyline with inherited solid fills, inline style, transforms, viewBox metadata and opacity. `SvgPath::to_shapes` samples transformed contours, checks crossing/touching/topology bounds, classifies nonzero/even-odd winding and contained holes; `filled_shapes` retains fill/opacity. Coordinates retain SVG +Y-down convention. No external entities/scripts, CSS engine, text, stroke mesh, gradients/images/use/masks/clip paths or viewport scaling; rejected rather than implying full SVG parity. Source-only, no cloud tests.

### Remaining ordinary math method adapters

Added Vector4 matrix-column position, Color generic typed setter/native JSON hex value, Quaternion native JSON value array, Box2 point setter, spherical/cylindrical Cartesian setters, Triangle indexed typed-attribute setter, and bounded strict Box3/Sphere/Plane JSON records/mutators. Nonfinite sentinel values cannot serialize as strict JSON. JS Euler/Quaternion mutation callback hooks remain an explicit model difference; Rust value ownership does not introduce hidden global callback mutation. Source-only.

### Closed nonconvex mesh plane slicing (not mesh-vs-mesh CSG)

`split_closed_mesh` / `BufferGeometry::cut_by_plane` implement a bounded two-sided plane split for embedded consistently outward-wound closed input, including concave surfaces, multiple disconnected cut contours, holes and nested islands. Input exact-position edge/vertex-link validation, one f64 shared crossing per welded edge, preserved source per-corner UV/color/normal with directional interpolation, explicit material IDs and cap material/color. Per-side unmatched boundary cycles reverse to cap orientation; projected exact dyadic predicates and containment classify rings, shape-cap triangulation maps to existing IDs and restores original simplified boundary chains only with monotonic/exact-positive triangles. Final directed boundary edges, cap Euler count, output vertex links, signed volume and f32 welded closure are checked. Opposite cap normals, caller epsilon snap and explicit precision/degenerate/touching/limit errors. This is not exact arithmetic, a proof of arbitrary input self-intersection freedom, arbitrary coincident/degenerate cuts or mesh-vs-mesh CSG. No cloud compilation/tests. Reference architecture: Manifold official design, mesh arrangements research, VTK closed surface clipping, pinned manifold-rust attribute provenance (no Apache source copied).

### Native core convenience methods

Object3D quaternion/euler/matrix rotation setters, Group remove/clear, scene predicate/ancestor traversal and true world-axis rotation retaining affine parent effects, frustum bounds queries, conservative instance sphere. BufferAttribute raw array copy, interleaved raw copy/set and transactional normalized tuple setters, BufferGeometryData index accessor/point geometry/quaternion/lookAt. Uniform groups name/usage/clear versioning and bounded decoded texture update-range descriptors. No hidden JS mutation callbacks or implicit GPU upload. Source-only, untested.

Additional base methods: LOD remove exact level distance retaining owned result/current index; batch slot validation and geometry bounds/sphere/capacity resize/reset/trailing-slot optimization without renumbering occupied IDs; native Scene world direction now uses -Z for camera nodes. GPU packing/crossfade/sort remain backend-specific and are not silently simulated.

### Curve and planar shape sampling (source-only)

`ArcLengthTable` is a borrowed reusable cumulative-length snapshot, with explicit absolute-distance and normalized-length lookup, tangent and spaced samples. Stock curves cannot be mutated while borrowed; custom interior-mutating curves must explicitly rebuild their snapshot. `Path::set_from_points` / `from_points`, `Shape::from_points` / `get_points_holes` / `extract_points`, and `ShapePath::spline_thru` complete ordinary authoring helpers. Generic trait-object curve serialization and shape UUID records remain incomplete. No test/compiler execution for this stage.

### Native planar path/shape record I/O (source-only)

Path/Shape local JSON supports r188 LineCurve, QuadraticBezierCurve, CubicBezierCurve, SplineCurve, EllipseCurve and ArcCurve control-point records, explicit closure, caller-supplied shape UUID and nested holes. Upstream exact leaf definitions at pinned r188 `src/extras/curves/` and `src/extras/core/`. Unsupported custom curve kinds, disconnected contour segments, nondefault arcLengthDivisions, and invalid sizes are explicit errors. Native f32 endpoint tolerance and Shape UUID ownership differ; this is not generic CurvePath trait-object serialization, nor full ObjectLoader shape-table handling. No cloud build/test.

### Shape-table geometry reconstruction (source-only)

ObjectLoader resolves local `shapes[]` UUID references for r188 ShapeGeometry and straight ExtrudeGeometry records. Multiple shapes keep their authored material groups, and native extrusion options use r188 defaults (bevel enabled for parsed Three JSON, unlike the older native convenience default). General curve-path extrusion and custom UVGenerator callbacks return unsupported; the crate's tessellation, bevel and UV layout remain native bounded algorithms rather than bit-identical upstream. Missing/duplicate shape UUIDs and unknown option fields fail. No cloud execution.

### Static local vertex and resource queries (source-only)

Mesh and TypedMesh now expose local vertex positions and attributes. Typed BufferGeometryData applies relative/absolute static morph influences to one row without baking a whole geometry; raw normal and tangent values are not implicitly normalized by the query. TypedMesh can reset its dictionary after geometry replacement; animation/skin influence remains #184. Source::get_size provides native checked image/array/volume/cube/compressed/external base dimensions (cube per-face, no device calls). Fog and FogExp2 local r188 hex color record writers take caller-provided names. No cloud tests.

### Native typed descriptor patches (source-only)

MaterialPatch and TexturePatch expose optional typed field replacement rather than arbitrary JS property writes. Missing fields preserve the old value; rejected scalar/shape validation leaves the previous descriptor intact. Compound material model, map and physical-state groups remain typed whole-group replacements; backend-specific validation and renderer upload remain separate. Replacement texture sources clear existing upload-range metadata. No cloud compile/test.

### Native raw TextureSource/Texture records and public UV transform (source-only)

Pinned r188 `src/textures/TextureSource.js`, `Texture.js`, `constants.js`: bounded local Uint8Array/Uint16Array/Float32Array 2D and six-face cube records, UUID-linked texture descriptors, shared source ownership in ObjectLoader, exact enum numeric IDs for admitted mappings/formats/filters/wrap and sRGB spaces. Nonlocal image data, compressed/volume/array/external resources, explicit internal format, normalized/backend-specific state, unsupported color space/mapping, padded rows and nonserialized matrix overrides are errors. Source UUID comes from caller. Native texture source dimensions use depth 1 for 2D storage. Public `transform_uv` now respects mapping short-circuit and authored wrap-before-flip ordering; `transform_uv_unwrapped` keeps the previous continuous transform for CPU sampling/repeat interpolation. Native source record does not serialize renderer resources. No cloud testing.

### Typed static instance morph authoring (source-only)

TypedInstancedMesh owns one Arc-shared typed geometry resource and separate matrices, linear colors, sparse independent per-instance target rows, and names. Query one posed local vertex, extract a single TypedMesh, or explicitly expand a bounded Group for existing CPU/GLB consumers. Static instances are not wired as one native GPU draw, nor a new automatic Node variant; animation ownership and real-time upload remain later work. No cloud compile/test.

### Named local ASCII mesh asset imports (source-only)

`STLLoader::parse_ascii`, `parse_ascii_grouped`, and `parse_auto` add named multi-solid strict ASCII triangle import alongside unchanged binary loader. `OBJLoader::parse_authoring` supports relative negative indices, simple planar quads and concave n-gons, vertex RGB extension converted from sRGB, explicit/flat/smoothing-group normals, ordered object/group/material runs and opaque mtllib labels. Shared bounded polygon triangulation preserves winding. ObjDocument and StlAsciiDocument convert to typed material groups. Legacy geometry-only parser methods remain intact; no MTL/URI loading, line/point/freeform geometry, forward indices, mixed UVs, nonplanar faces or ambiguous projection. Input, label, polygon and output budgets are explicit. Based on pinned upstream addon public API and Wavefront/STL format references; no cloud tests.

### Typed buffer record I/O (source-only)

Native r188 ordinary BufferAttribute and instanced descriptor JSON includes typed scalar names including Float16Array, numeric values and usage. InterleavedBuffer/Attribute record writing emits explicit caller UUID/key plus canonical little-endian u32 words and stride/offset; byte lengths not divisible by four reject. BufferGeometryLoader resolves local interleaved ArrayBuffer records into packed attributes under an aggregate expansion/work budget, preserving scalar/normalized/usage. `parse_instanced` handles instance-count descriptor with ordinary vertex-rate data; per-instance-rate attribute records remain separate typed values and are not silently flattened. GPU type other than native FloatType and indirect data are explicitly unsupported. Raw bytes never interpreted as device addresses. No cloud compilation/tests.

### Standalone 3D curve records and tube constructors (source-only)

CurveRecord3 supports native r188 LineCurve3, QuadraticBezierCurve3, CubicBezierCurve3 and CatmullRomCurve3 typed record parameters and actual Curve sampling. Flat CurvePathRecord3 owns serializable known child curves, closure flag and conversion to generic native CurvePath3. Default arc-length sampling only; generic/custom/nested trait-object serialization unsupported. Native ObjectLoader reconstructs TubeGeometry from admitted standalone built-in path records and r188 parameters, not user-defined or CurvePath records (also a stated upstream TubeGeometry.fromJSON limitation). No cloud compilation/test.

### Core-method ledger reconciliation (source-only)

The earlier 408621b ledger described planned adapter names that did not all enter the code diff. This correction adds the missing actual Object3D quaternion/Euler/matrix rotation, parentless/world-axis operation, Group removal/clear and instance bounds; Scene predicate paths/ancestor traversal/checked affine rotation/clear/frustum; BufferAttribute copy, InterleavedBuffer set/copy and attribute tuple writes, typed geometry get_index/set_from_points/apply_quaternion/look_at; UniformsGroup name/usage/clear versioning; LOD removal/current level/transition weights; BatchedMesh ID validation/geometry bounds/capacity and stable tail trimming. Explicitly correct internal BatchedMesh render-list methods and native defaults/Drop/visibility alternatives. LOD transition blending is renderer-specific; CPU preview returns unsupported, not a silent single-level blend. Public names are checked against the changed source, not a proof of compilation. No cloud build/test.

### LOD scene record round trip (source-only)

Native ObjectLoader and scene JSON exporter now handle r188 LOD autoUpdate/transition flags, ordered distance/hysteresis levels and UUID-linked owned child objects. Emitted level object IDs refer to the actual child-root record, including any generated transform group. Missing/repeated or extraneous child references fail. Runtime camera-derived progress is intentionally not serialized; explicit update recomputes it. CPU studio still rejects transition blending, GLB/other exporters still reject LOD scene semantics rather than flattening them. No cloud compile/test.

### Static typed line and point morph authoring (source-only)

TypedLine and TypedPoints retain authoritative BufferGeometryData, static morph dictionary/influences and local vertex queries. LineTopology selects strip/loop/segments with explicit baked native Node; TypedPoints converts indexed/draw-range positions and RGB channels to a native Points view, rejecting nonopaque alpha. StaticMorphState exposes checked reset/names/weights and named edits. Extra attributes/material groups unsupported rather than silently discarded; legacy nodes still do not carry live typed morph state, animation/render and full nontriangle JSON morph semantics remain later work. The direct-core-method ledger now maps base methods to actual native source, deliberate ownership/platform differences or later stages; it is not proof of full r188 implementation. No cloud compilation or tests.

### Grouped open curve sweep and native extrudePath (source-only)

Existing bounded open 3D curve sweep now exposes `try_from_curve_grouped` and `try_from_shapes_curve_grouped`: cap vs side material ranges are counted from the already-built straight cap before bending, not re-triangulated or classified by world z. ObjectLoader accepts known r188 built-in `extrudePath` records using CurveRecord3; path mode ignores depth/disables bevel per upstream. Closed-loop, custom/nested curves, custom UV generators and arbitrary sweep self-intersection remain unsupported/unverified. No cloud compile/test.

### Static glTF EXT_mesh_gpu_instancing (source-only)

Ratified official [Khronos EXT_mesh_gpu_instancing](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Vendor/EXT_mesh_gpu_instancing): matching accessor counts, FLOAT translation/scale, FLOAT or signed normalized byte/short quaternion, checked normalized TRS matrix in node-local space, default omitted channels. Ordinary triangle primitives retain shared geometry/instance matrices; multiprimitive sets use a native transform group. Typed static vertex/morph data retains real values through explicit bounded Group expansion until a direct typed instance Node is available. No original uninstanced duplicate, custom instance attributes, nontriangle instancing, combined camera/light extension, or GPU draw claim. Export remains ordinary glTF shared mesh nodes; no extension writer yet. No cloud compile/test.

### Opt-in compact static glTF instance export (source-only)

`export_glb_with_gpu_instances` and `export_gltf_json_with_gpu_instances` write EXT_mesh_gpu_instancing with explicit FLOAT translation/rotation/scale arrays, one ordinary mesh and the required extension marker. Default export is unchanged. Instances with individual colors/names/visibility/other metadata or manual matrices not decomposable/reconstructable as TRS within f32 tolerance retain ordinary shared-mesh child export instead of losing data. No custom instance attribute encoding or GPU execution. Original `instanced_glb` local example exercises 64 shared procedural instances and checks the imported native node; not run in cloud.

### r188 rough diffuse and retroreflective material additions (source-only)

Exact source comparison of r188 MeshPhysicalMaterial.js and physical shader chunks revealed `diffuseRoughness` / `diffuseRoughnessMap` and `retroreflectivity`. Native PhysicalParameters/MaterialTextures now store those checked fields and map channel, plus the deprecated reflectivity↔IOR view. CPU studio uses independently factored EON rough diffuse single/multiple scattering and directional albedo (Portsmouth et al., 2025, JCGT 14(1) [article](https://jcgt.org/published/0014/01/06/)) and mixes a second reflected-view GGX direct specular lobe, following r188 convention. Zero settings retain the previous scalar path. Existing studio environment, combined iridescence and layered BRDF approximations remain; no exact shader/GPU or visual parity claim. Native Three material JSON writes roughness/retroreflectivity and r188 individual iridescence thickness limits, reads older range/reflectivity input; physical Standard data is emitted as Physical, high nonrepresentable native IOR/error and unsupported textured record cases remain explicit. Standard glTF writer rejects the two unrepresented physical properties instead of dropping them. No cloud compilation or visual test.

### Inherited r188 standard material map contracts (source-only)

MeshStandardMaterial now has validated light-map/environment intensity, ordered environment rotation, normal-map tangent/object type, bump scale, displacement scale/bias plus typed wireframe cap/join descriptors. Local native JSON reads/writes these source-level r188 fields. CPU preview accepts bounded per-material cube/equirect reflection environment, baked light map, object-space normal transform, map-based directional finite-difference bump approximation and per-vertex displacement along original local normals (no added tessellation or reconstructed displaced normals). Tangent normal map takes precedence over bump. Per-material env override and baked light are separately intensity-scaled in the studio; physical lighting remains a native approximation, not exact renderer parity. Standard glTF rejects non-tangent normal maps and unsupported map resources; wireframe remains later renderer, not silently rendered. No cloud compile/test.

### CPU shadow-only receiver material (source-only)

ShadowMaterial now has an explicit CPU preview path: transparent receiver alpha is opacity × (1 − accumulated geometric light visibility), following the r188 shadow-mask material model, using the existing bounded BVH ray queries. Directional/point/spot ray visibility and four-tap sampled area visibility contribute; explicit receive_shadow is honored, no implicit shadow from fitted default lamps. Material base color/fog and sorted transparent composition are retained. This is geometric ray shadow reception, not a PCF/shadow-atlas implementation, and transparent shadow casting remains unsupported. No cloud rendering or tests.

### Native light projection, photometric texture and shadow parameter authoring (source-only)

Pinned r188 SpotLight, IESSpotLight, ProjectorLight, related nodes and LightShadow source: native SpotProjection / IESSpotLight / ProjectorLight now carry local projected and photometric texture resources with focus/aspect, ordinary cone fallback and bounded CPU evaluation (tilt/twist IES red-channel lookup, projected RGB, rectangle edge fade approximation). No IES file loading or external source access. Point/spot luminous power conventions, typed ShadowParameters (intensity, normal/depth bias, radius, blur/map size/type, flags), optional native shadow CameraNode, and linked point/spot shadow descriptions are present. CPU geometric direct visibility/shadow-only material now honor intensity and world normal bias; map depth bias/radius/blur/size/type/camera remain descriptors for renderer stage. Native Three JSON preserves scalar shadow/camera records and spot focus/aspect; namespaced glTF shadow scalars preserve native round-trip but standard viewers ignore them. Projected/IES texture and custom shadow camera export unsupported in standard glTF rather than dropped. No cloud compilation/visual verification.

### Local IES LM-63 photometric profiles (source-only)

Original IESLoader parser follows pinned r188 IESLoader.js angular layout and public LM-63 Type C format. Strict 1991/1995/2002 TILT=NONE profiles, measured vertical/horizontal samples, rotational/quadrant/half/full symmetry and supported legacy quarter-turn plane, interpolation, actual adjusted candela and peak-normalized decoded Red F32 180×1 or 180×360 texture. Texture lookup uses tilt endpoint texel centers and repeat twist, matching native IESSpotLight. Unmeasured vertical hemisphere is zero; unknown header labels unexecuted, external/included TILT, other photometric types, incomplete ambiguous sweeps and malformed seams rejected. No implicit file access, renderer solver, compile/test.

### Local KTX1 authored mip resources (source-only)

Native KTXLoader follows pinned r188 addon and [Khronos KTX1 specification](https://registry.khronos.org/KTX/specs/1.0/ktxspec.v1.html): checked little/big-endian headers, key/value metadata including opaque orientation, exact size/row/face/mip padding, bounded 2D/cube/2D array and raw U8 volume levels. Known sized R/RG/RGB/RGBA and sRGB formats plus unsigned BC1–5, ETC/EAC, ASTC 2D and PVRTC1 block descriptors. CPU decode uses existing BC or native raw U8 path; remaining compressed block families are opaque descriptors pending codec/backend. Authored mip chain constructor preserves explicit levels, base texture extraction explicit, metadata does not invent orientation transforms. KTX2/Basis transcoding, compressed volume/cube arrays, unsupported scalar formats and ambiguous payloads reject. No cloud compilation/test.

- `KTX2Loader` source foundation: explicit known VkFormat, no supercompression, single-plane basic DFD with supported linear/sRGB straight alpha, indexed tight mip levels, 2D/array/cube/raw volume, retained original DFD/metadata. Basis/UASTC, compressed volume, cube arrays, 1D, signed/non-U8 raw, additional DFD/color conventions and all supercompression remain explicit unsupported; no GPU upload or local verification. DFD compressed sample qualifiers are only structurally checked against block extent, not full semantic validation. Reference [Khronos KTX2](https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html).

### Local 3D LUT authoring (source-only)

Pinned r188 LUTCubeLoader/LUT3dlLoader source conventions: strict `.cube` 3D size/title/domain, red-fastest local volume; integer-grid `.3dl` with blue-fastest source converted to red-fastest, inferred unsigned output depth and retained input grid. Explicit U8 quantization rejects outside-unit outputs; Float32 preserves finite HDR/excursions. Checked trilinear sampling operates in the LUT's own numerical encoding and supports nonuniform grid; native 3D texture conversion requires uniform spacing and caller domain remap. One-dimensional/shaper/mesh dialects are explicit unsupported. No GPU/post-processing code or cloud verification.

### Local ordinary point-model PCD loader (source-only)

Source compared to r188 PCDLoader and [PCL PCD 0.7 format](https://pointclouds.org/documentation/tutorials/pcd_file_format.html). Bounded ASCII and fixed-layout binary, field-major LZF binary-compressed, explicit endian, organized dimensions/viewpoint metadata, packed RGB-to-linear, position/normal channel grouping and typed custom numeric attributes (including intensity/label). Legacy point view is explicit positions/colors projection, not a claim that extra attributes are rendered. Nonfinite position records, unsupported scalar types/header dialects and compressed padding fields reject. No sensor acquisition, external access or cloud verification.

### Local OBJ/MTL material-library binding (source-only)

Compared pinned r188 MTLLoader source: local Phong material definitions, sRGB RGB conversion, optional 255 normalization/zero handling/inverted Tr, explicit map descriptors (diffuse/specular/emissive/normal/bump/displacement/alpha), bounded scale/offset/clamp and bump/displacement factors. `materials_for_obj` maps caller-supplied local texture resources into OBJ material slots in original order; missing resources or unsupported dialects fail rather than silently substitute. Ambient/illumination/optical density metadata retained but not treated as separate material solver. Native 2D binding rejects nondefault third texture coordinates. No remote resource resolution, shader/GPU or cloud verification.

- `ObjDocument::into_named_group` and `MtlDocument::into_obj_group` preserve object index/name and group/smoothing/slot metadata, create one owned child mesh per authored part via checked material groups; `StlAsciiDocument::into_named_group` preserves solid names. Reject incomplete/gapped/invalid ranges or unresolved named material resources. Local compile/export verification pending.

### Native typed BufferGeometryUtils foundation (source-only)

Pinned r188 addon counterpart: raw scalar-compatible `merge_attributes`, geometry concatenation with index offsets/morph slots and explicit group policy, deep clone/remap, owned-byte estimate including morphs, tolerance-grid weld using all base and morph channels (native seam-preserving distinction), complete triangle group sort/coalescing, strip/fan index conversion. Reject incompatible attributes, partial draws or grouped strips rather than erasing render state. Interleaving, creased-normal and tangent suite still separate; no cloud validation.

- BufferGeometryUtils continued: homogeneous typed shared `InterleavedAttributes` packing/remap/deinterleaving with one owned allocation, raw normalization/layout and per-view names; packed native geometry conversion and static typed morph bake. `to_creased_normals` nonindexed triangle copy, quantized position buckets and face-specific angle averaging with bounded incidence work; degenerate triangles, stale tangents/normal morphs, partial draws reject. Native static morphology only; no skinned solver/MikkTSpace guarantee, no cloud validation.

- Tangent source utility: native original angle-weighted per-corner solver with position/normal/UV and orientation seams, Gram-Schmidt and checked handedness; packed/quantized signed normal output support. MikkTSpace-named adapter accepts the caller's actual typed solver, not a built-in exact implementation. Explicit sign flip matches the upstream wrapper boundary, independent native solver is not exact Mikk. Degenerate/morphed geometric inputs require a separate bake/fix; no dependencies or cloud tests.

### Native ordinary surface sampling (source-only)

Pinned r188 MeshSurfaceSampler: borrowed immutable typed triangle geometry, one-time bounded area/optional vertex-channel weighted cumulative f64 distribution with O(log n) face lookup, explicit caller RNG/variates and barycentric interpolation of position/normal/linear color/alpha/UV. Zero probability faces excluded, invalid weights/precision collapse/partial draws/active morph records rejected; caller may bake/extract geometry explicitly. Local coordinates only, no hidden world transform or runtime visual/testing claim.

### Native convex hull and ConvexGeometry (source-only)

Pinned r188 addon API comparison. Independent bounded incremental convex hull from finite noncoplanar points: wide initial tetrahedron, outward face planes, visible patch cancellation/single horizon, full input enclosure check and existing independent ConvexSolid manifold validation. Explicit tolerance in world units, point/ray query, flat normals, ordinary Node/Scene base-point traversal with authored transforms/instance matrices. Native algorithm is not the upstream Quickhull acceleration or exact predicates; nearly coplanar/precision-ambiguous cases fail explicitly, work/vertex/face limits apply. This is convex hull generation and not arbitrary exact mesh-vs-mesh CSG. No cloud verification.

### ParametricGeometry and ordinary surface functions (source-only)

Pinned r188 addon source comparison: regular UV-indexed surface grid with original f64 callback contract, bounded central/endpoint differences or caller analytic derivatives/normals, finite f32 mesh output. Explicit options and analytic plane/curved-plane/Möbius/Klein immersion functions. Singular derivatives reject unless the caller supplies valid normals. No callback serialization, closed-solids/topological guarantee for immersed/nonorientable surfaces, or cloud verification.

### Native static decal projection (source-only)

Pinned r188 DecalGeometry: bounded six-plane polygon clipping of authored triangles in oriented box coordinates, generated projector UV, transformed/interpolated normals and optional linear vertex colors, mirrored world winding correction, world-space native mesh. Explicit composed matrix for parented mesh, empty intersection as None, precision/shape/size failures checked. Distortion around corners/polygon offset remain caller rendering concerns; no cloud compile/visual test.

### Local baseline JPEG texture decode and glTF resource integration (source-only)

Original bounded ITU-T T.81 / JFIF decoder: SOF0 8-bit single sequential Huffman scan, transmitted DQT/DHT, DC predictors/AC zigzag, byte stuffing/restarts, separable IDCT with DC-only fast path, padded MCU planes and centered chroma interpolation. Grayscale and conventional/declared YCbCr RGBA8 only, full-resolution direct sample path. Data URI/GLB bufferView/caller-supplied JPEG resource integrated with MIME matching; ICC/Exif display transforms ignored (glTF determines texture encoding). Progressive/multiscan/arithmetic/lossless/CMYK/direct Adobe RGB and unsupported sampling reject, no blanket JPEG compliance or cloud verification.

- Baseline sequential JPEG continuation: separate component scans (single-component data-unit MCU or multi-component frame MCU), preserve decoded planes across scans, per-scan predictors/restarts, reject repeated/missing components, require final EOI. Progressive remains unsupported. Source-only, local independent fixtures still needed.

- Progressive JPEG source stage (supersedes earlier progressive unsupported status for admitted streams): SOF2 8-bit Huffman spectral selection and successive approximation, first/refined DC and AC, EOBRUN and zero-run refinement, per-component coefficient and quant-table ownership, scan-order validation, restart reset, coefficient/scan/work bounds, final dequantization/IDCT. Strict complete band progression to bit zero only; intentionally incomplete progression, changing quant tables, 16-bit quant tables, arithmetic/CMYK/direct RGB remain explicit unsupported. No cloud verification or broad conformance claim.

### Native baseline JPEG encoding (source-only)

Original JFIF writer using T.81 Annex K quant tables, quality 1–100, grayscale or opaque RGB/RGBA, selectable 4:4:4/4:2:2/4:2:0 chroma, edge replication, separable FDCT/DC-only fast path, measured symbol histogram and length-limited canonical Huffman tables with reserved all-ones code, stuffing/padding/restarts. Explicit no alpha compositing, ICC/Exif, progressive encoding or GPU path. Existing glTF exporter remains PNG by default (no lossy behavior change). No cloud validation; local independent JPEG interoperability/quality/round-trip checks remain.

- Opt-in native glTF texture encoding: `GltfContainerOptions` and `GltfTextureEncoding::OpaqueSrgbJpeg` choose baseline JPEG only for fully opaque encoded sRGB maps. Data maps and alpha-bearing maps always remain PNG, and original export functions/default adapter preserve previous PNG behavior; GPU instance choice remains independent. `GLTFExporter::parse_with_container_options` exposes same container options with existing visibility/TRS preflight. MIME and view lengths match actual encoded bytes. Local scene fixtures unverified.

- Native KTX2 outer Zlib supercompression scheme 3 added for existing explicit VkFormat subset: required one-byte alignment, checked independent mip compressed/uncompressed sizes, aggregate budget, exact bounded RFC1950/1951 inflate/checksum, common raw/opaque block texture levels. Per compressed level 64 MiB inflate bound, retained `Ktx2Supercompression` descriptor. Basis/UASTC/Zstd remain unsupported; no cloud tests.

### Native local OpenEXR scanline foundation (source-only)

Pinned r188 EXRLoader and official OpenEXR FileLayout: single-part scanline NONE/RLE/ZIPS/ZIP, offset table/top-down within chunk, increasing/decreasing file order, exact typed UINT/HALF/FLOAT raw channels including arbitrary named channels and original header attributes/data/display windows. Bounded pixels/channel samples/chunks, exact RLE/Zlib plus byte predictor/deinterleave. Explicit RGB/Y(A) or caller-selected finite RGBA F32 projection, original nonfinite/channel bits retained in ExrImage, no gamut transform/padding/unpremultiplication. Subsampled channels, tiled/deep/multipart, PIZ/PXR24/B44/DWA and other modes reject. No cloud verification.

- EXR PXR24 scanline mode 5 (16-line blocks) source path: compare r188 EXRLoader and official OpenEXR v3.2.4 ImfPxr24Compressor, exact bounded zlib length and per-row/channel big-endian differential byte plane reconstruction. UINT/HALF words retained, compressed FLOAT reconstructs rounded upper 24 bits as specified; raw fallback remains raw. No cloud verification.

- EXR B44/B44A 32-line scanline chunks: independent 4×4 HALF ordered-word block reconstruction with 6-bit biased deltas, canonical B44A flat blocks, cropped edges, channel-major unchanged UINT/FLOAT words restored to scanline layout, pLinear inverse 8·log half mapping. Strict reserved-tag checks, raw fallback and exact chunk bounds. No cloud verification; pLinear numerical/bit-exact behavior requires independent local comparison.

- EXR PIZ (32-line) scanline path: range bitmap/LUT, checked longest-first canonical Huffman (up to 58 bits), zero-length table runs and repeated-last words, exact encoded/table/data sizes and prefix-region admission, hierarchical 14-/16-bit integer wavelet for each channel word with odd edge handling, little-endian row reconstruction. Range/lookup overflow rejects, raw fallback retained. Source comparison against official OpenEXR v3.2.4 ImfHuf/ImfWav/ImfPizCompressor and r188; no compiled/fixture verification.

### Native EXR write and bounded Zlib encoder (source-only)

Pinned r188 EXRExporter comparison: caller-owned texture RGBA/RGB/Y -> HALF/FLOAT, explicit raw ExrImage channel export preserving UINT/HALF/FLOAT bits, data/display windows and bounded header metadata. Scanline NONE/RLE/ZIPS/ZIP, increasing/decreasing offset table, channel serialization, predictor/reorder, RLE, and exact raw fallback when compressed bytes are not smaller. Original RFC1950/1951 fixed-Huffman LZ77 writer uses 32 KiB ring, 32-candidate/64M comparison cap, stored fallback/checksum. Existing PNG default unchanged. PIZ/B44/PXR24/DWA write and GPU target readback remain unsupported. No cloud verification.

- EXR one-level tiled source stage: checked tile description/version flag, level-zero tile offsets and chunk coordinates, clipped right/bottom extents, random/decreasing/increasing physical order, shared ordinary codec reconstruction into the original data-window grid. `ExrStorage` describes scanline vs one-level tiles. Multilevel mip/rip/deep/multipart and subsampled channels remain unsupported; writer remains explicitly scanline. No cloud verification.

### Optional lossless compressed PNG output (source-only)

Native `encode_png_rgba8_compressed`: deterministic per-row minimum signed-residual heuristic across all PNG filters (None/Sub/Up/Average/Paeth), existing bounded RFC1950 fixed-Huffman/LZ77 writer with stored fallback, same RGBA8/sRGB metadata. Explicit `GltfTextureEncoding::CompressedPng` uses this path for all maps; existing uncompressed PNG default and JPEG fallback remain unchanged. No cloud measurement or byte-interoperability verification.

### Spatial addon volumes

Pinned r188 `examples/jsm/math/OBB.js` and `Capsule.js`: native `OBB` and `Capsule` implement finite checked construction, containment, box/sphere queries, OBB 15-axis SAT with world-distance tolerance, plane and ray intersection, checked affine basis transform, and a piecewise-quadratic segment/box minimum distance rather than upstream's conservative capsule test. f32 stored fields/f64 intermediate geometry; shear, projective and singular OBB transforms explicitly rejected. Local validation required.

### Procedural noise and scalar palettes

Compared r188 `ImprovedNoise`, `SimplexNoise`, `ColorConverter`, `Lut` addons: original fixed-lattice Perlin evaluation with 2002 standard numerical permutation, seeded or caller-table option; 2D/3D/4D rank-based simplex with deterministic default and explicit caller random/table compatibility; finite bounded coordinates. Standard HSV↔linear RGB, named linear RGB scalar palette stops, custom stop tables, range and nearest-color lookup, owned RGBA8 strip instead of DOM canvas. Exact floating rounding/JS tie behavior and visual interoperability need local checks; no cloud verification.

### Native Mikkelsen triangle-corner rules (source-only)

Compared upstream MikkTSpace C `3e895b49d05ea07e4c2133156cfa94369e19e409`, `bevy_mikktspace` `9de78a281bca0505142da521eb5152146da28656` (Cargo version 1.0.0) and r188 `BufferGeometryUtils`. Independent finite triangle-list `MikkTriangleTangentSpace`: exact authored position/normal/UV weld, deterministic opposite-edge matching, edge-connected same-orientation groups, first-group inheritance for UV-singular faces, projected first derivatives and projected corner angle, per-corner angular subgroup filter, collapsed triangle recovery from identical corners. Bounded iterative traversal and 64M subgroup comparisons; no recursive stack or unbounded quadratic cache. Explicit selected UV name and sign flip; previous angle-weighted approximation and caller-solver adapter remain separate. Not byte-exact C/Bevy compatibility: f64 math, deterministic edge pairing (not upstream legacy sort bug), no quad-origin reconstruction, strict failure for unresolvable/zero tangents and invalid normals. Local oracle comparison (including disconnected equal vertices, mirrored seams, singular UVs, collapsed geometry, tangent sign) against C/Bevy with corrected features off and Khronos normal-tangent samples is needed. Do not blindly apply Three.js sign negation to glTF; choose convention with actual normal UV set.

- Material-aware native triangle tangent adapter for `TypedMesh`: full nonoverlapping triangle group coverage, per-material normal/clearcoat selected UV0–3, independent batches by UV set with shared-edge grouping within each batch, original expanded corner order, group/attribute preservation, original normal scalar tangent quantization, explicit fallback channel and sign. Reject incompatible normal/clearcoat channels or object-space normal mapping instead of silently selecting UV0. Does not automatically alter imports or bake texture transforms. Local verification required.

### Native tessellation modifier

Compared r188 `TessellateModifier`. Native `modify` / `modify_with_report`: nonindexed triangle output, split **all** overlength edges each round (consistent subdivision of originally matching shared edges), 1/2/3-edge triangulation, shorter interior diagonal choice, original winding/group ordering, scalar interpolation from original barycentrics, exact authored corner tuples, normalized integer/float data. Bounded 16 rounds, output and scalar caps; explicit remaining overlength count after output rounding. Existing tangent/morphs and categorical nonnormalized integer data are rejected for deliberate recomputation or caller policy. Generated normals are linearly interpolated as in source modifier (not silently replaced by smooth normals). Does not weld or repair input T-junctions. Local validation required.

- `EdgeSplitModifier`: indexed native sharp-edge split with opposite directed edge matching, DSU edge-connected smooth fans constrained by face-normal cutoff, exact duplicate raw attribute tuples and original group/range index order. Nonindexed input welds non-normal attributes using explicit tolerance, source normals kept for unsplit original indexed vertices if requested, area-weighted normals for changed fans only when input contains normals. Disconnected coincident fans remain separate; nonmanifold pair choice deterministic; zero-area faces and tangent/morph data rejected. Different from source greedy vertex-face grouping, no exact topology claim; local validation required.

### Native conservative simplification modifier

Compared r188 `SimplifyModifier` (meshoptimizer-powered) and pinned meshoptimizer `f098fa617d9e063e47b1729a05bd15ba6e1db9e7` source/README. Original endpoint-only QEM: normalized area-weighted original plane quadrics retained and merged through collapses; exact shared topology, lock open boundaries/material-group boundaries and duplicate-position seams, single fan admission, vertex and edge link checks including tetrahedral duplicate case, face normal flip/degenerate checks, independent disjoint one-ring batches, compact surviving raw attribute tuples and preserve material groups. Bounded passes, 64M work cap and mesh size; reports reached target and maximum accepted plane RMS error rather than promising requested vertex count. No Hausdorff bound, attribute-error quadrics, position optimization, permissive collapse, meshoptimizer parity or mesh self-intersection guarantee; tangent/morphs reject. This is an independently implemented conservative LOD foundation; local validation/build required.

### Native triangle BVH volume queries

r188 Octree ordinary `getBoxTriangles`/`getSphereTriangles` and closest-point geometry compared. Existing median `TriangleBvh` gains a bounded f64 nearest surface query (point/box lower bound, child ordering, stable tie by original triangle), exact triangle/AABB 13-axis SAT and sphere/triangle closest-point overlap, sorted source indices with explicit work/result limits. This is BVH native geometry, not a claim of upstream octree contact response semantics. No change to SDF generalized winding path; no cloud benchmark or test.

- BVH capsule and OBB volume overlap: segment/triangle face crossing, endpoint-to-face and edge-pair minima; exact local-frame triangle/OBB SAT, original source triangle accessor. No deformation, penetration response or moving physics integration. Work/result bounds unchanged, sorted original indices, local geometry checks required.

### Native Octree addon

Pinned r188 `examples/jsm/math/Octree.js`. Native bounded octree with configurable box/max level/leaf count, actual static authored triangles, rebuild-on-edit, single-owner child insertion (spanning triangles stay at parent instead of duplication), conservative sorted unique ray/box/sphere/capsule candidate IDs, exact narrow volume overlaps and nearest ray with caller backface policy. Static affine graph extraction covers ordinary/typed/instanced/batched/multi mesh plus group traversal and object Layers; LOD selection explicitly rejects. Upstream penetration-response (`boxIntersect`, `sphereIntersect`, `capsuleIntersect`) is **not** represented as a false equivalent: native overlap is geometric only. Skinned/morphed dynamic surface and simulation remain out of scope; no cloud verification.

### Native local TIFF texture loader

Pinned r188 `TIFFLoader` (UTIF adapter), TIFF 6.0 specification (1992, https://www.itu.int/itudoc/itu-t/com16/tiff-fx/docs/tiff6.pdf) and libtiff `4e86ccb379248d6b9d0183962f2192357c25bf9c` LZW source comparison. Original classic TIFF IFD/strip decoder: little/big endian, explicit page chain with cycle/64-page cap, chunky/separate samples, grayscale White/BlackIsZero/RGB/palette, 1/2/4/8/16-bit unsigned admitted layouts, associated/unassociated alpha and orientation 1–8, raw/PackBits/MSB early-change LZW/Zlib Deflate with horizontal predictor, bounds and memory caps. Upstream-compatible first page RGBA8 plus native `parse_page` with higher precision metadata. Tiled/BigTIFF, alternate FillOrder, nonunsigned/mixed-depth, CCITT/JPEG, YCbCr/CMYK, ICC and extra metadata not handled. No cloud verification.

- Native classic TIFF tiled storage: TiffStorage identifies strips vs full padded tiles, ordered tile grid/planar slots, horizontal predictor resets within tile rows, cropped output edges, same four codecs, aggregate encoded and padded decoded work/memory caps. Requires positive 16-multiple tile dimensions and full edge tile payloads; no ambiguous strip+tile metadata. BigTIFF remains separate. No cloud verification.

- Bounded BigTIFF container admission (LibTIFF BigTIFF design https://libtiff.gitlab.io/libtiff/specification/bigtiff.html): version 43, exact 8-byte pointer format/reserved word, 64-bit IFD counts/offsets/next pointer and 8-byte inline fields, admitted LONG8/IFD8 numeric arrays with checked conversion to the existing bounded in-memory image sizes. Header/IFD/external tag alignment validated. Same tiled/strip image decoders and 128 MiB input cap; does not pretend to accept huge streaming TIFF files. Local validation required.

- TIFF finite IEEE F32 grayscale/RGB(A): SampleFormat 3, 32-bit native precision for selected page, literal endian samples or Predictor 3 significance-byte plane unshuffle after component-stride byte differencing (libtiff `tif_predict.c` at fixed `4e86ccb`). Strip/tile/planar layouts shared, alpha straight conversion and bounded memory, default first-page RGBA8 clamps; nonfinite samples, unsupported sample formats and mixed depths reject. No cloud verification.

### Typed PLY loader expansion

Compared r188 `PLYLoader` property descriptor/body and face handling. Explicit `parse_typed` supports local ASCII/binary LE/BE PLY1.0, property renaming and standard aliases, caller-mapped scalar custom attributes (uniform raw type, mixed types promoted f64), typed positions/normals/UV, linear RGB(A), point sets and triangle/quad decoding with exact source quad split, per-face texcoord/color override via corner expansion, comments/object-info and bounded skip of unknown elements/properties. Legacy strict triangle `parse` unchanged. Malformed/partial attributes, non-triangle/quad polygons (rather than silently omitting faces), list-valued custom attributes and external resources reject. Local validation required.

- Native typed exporter `PLYExporter::parse_typed`: local points/triangles, ASCII/binary endian, original vertex scalar types (normalized interpreted values promoted f64; half promoted f32), named custom property mapping, selectable sRGB U8/U16/F32 plus linear alpha, preserved safe ASCII comments/object info and bounded output. Indexed point order expanded; nonindexed triangles gain sequential faces. Groups/unmapped data require explicit drop options, morph/range rejected. Original exporter remains unchanged; scene-world traversal still separate. Local validation required.

- Native r188-style static PLY scene flattening: `parse_scene` / `parse_node`, ordinary/typed/multiprimitive/instanced/batched meshes and point sets; visibility choice, finite affine world transforms, inverse-transpose normals and reflected winding, explicit instance color factors, static authored morph bake, F64 attribute alignment, custom mappings, reject missing channels or explicitly fill standard normal/UV/color defaults. Mixed mesh/point output stores point vertices without faces. Bounds on nodes, parts, vertices, scalars; LOD rejects and nonmesh/point drawables excluded. PLY cannot preserve hierarchy, material/texture, or dynamic animation/renderer state. Local validation required.

### Native typed STL and binary color

Pinned r188 `STLLoader` binary detection and Magics `COLOR=rgba` semantics compared. Explicit typed reader: byte-count binary detection preceding ASCII, native nonindexed position/normal and optional RGBA, geometric or exact finite authored facet normals for both ASCII and binary, ASCII solids+groups preserved. Magics per-facet 5-bit RGB / header default alpha, converted sRGB→linear; explicit VisCAM/SolidView reversed bit convention with caller default color; ambiguous nonzero facet attribute without chosen color convention rejects. Original strict uncolored and grouped APIs retain behavior. Local validation required.

- Native opt-in Magics binary STL writer `STLExporter::parse_magics`: COLOR=RGB8/A8 header, facet normals from geometry, 5-bit sRGB per-face values or header fallback. Finite f32 positions, strict triangle full range; require single global quantized alpha and uniform quantized face color, reject unsupported gradients and morph; caller explicitly permits group/unmapped attribute drop. Ordinary plain exporter remains default. Local interoperability required.

### Native mixed OBJ authoring loader

Compared r188 `OBJLoader` line/point records and vertex-only fallback. `parse_mixed` shares existing original single-pass surface authoring parser for v/vt/vn/f (including smoothing/material/group handling) with new l/p auxiliary typed geometry: positive/negative source indices, UV-complete line strips converted to explicit adjacent index pairs, point records/nonindexed vertex-only fallback, linear vertex RGB with white default, object/group/material labels and opaque MTL refs. Surface parts and auxiliary record order retained separately (not a single mixed topology). Native typed auxiliary geometry preserves attributes unsupported by simple LineObject rendering. Old strict triangle `parse_authoring` still rejects l/p; no external resolution or renderer integration. Local validation required.

- Native mixed OBJ export: ordered `ObjRecordRef` surface/auxiliary runs (surface runs split at intervening l/p records), object/group/material/smoothing names, opaque mtllib references, exact corner position/UV/normal and optionally sRGB vertex RGB, line-segment UV references and point records. Validates record uniqueness, surface ranges and material ordering, rejects unsupported per-vertex alpha/implicit default-material reset rather than inventing another material. No MTL file generation or external material access. Local round-trip validation required.

### Optional independent tone/exposure display math

Pinned r188 `tonemapping_pars_fragment.glsl.js`, `tonemapping_fragment`, `WebGLBackground`, `meshphysical` compared. `ToneMappingSettings` defaults to Three-style NoToneMapping/1 exposure (identity including exposure bypass), explicit Linear exposure+saturation and Reinhard, LegacyStudio adaptation. Input finite nonnegative active RGB radiance, output remains linear; material bypass ignores exposure. The historic CPU curve remains explicitly available via StudioDisplaySettings::legacy() (LegacyStudio, exposure 1, background opt-in false). `render_studio_with_display`, `render_camera_with_display`, `render_four_views_with_display` map full RGB after lighting, use old path for legacy Basic/Shadow/debug, optionally map background, and keep final sRGB transfer in encode. Existing preview alpha/fog remain display-linear composition, not exact renderer pipeline. No claim for metal appearance root cause, no cloud validation.

- Additional r188 tone mapping curves in independent native f64 intermediates: Cineon (Hejl/Burgess-Dawson with inverse display gamma), ACESFilmic with AP1/RRT-ODT input/output matrices plus Three exposure /0.6, AgX Rec.2020/inset/outset and log2/sigmoid/default look/linearization/gamut clamp, PBR Neutral shared RGB minimum/peak shoulder and desaturation. None is incorrectly applied independently per channel where matrix/chroma coupling is required. Explicit caller custom curve adapter with exposure and material bypass; no shader execution. StudioDisplaySettings::three_default selects NoToneMapping, exposure1; historic preview remains available via LegacyStudio; the current preview default is Neutral. Reference coefficients pinned r188, not demonstrated bit-identical GLSL or proof of previous appearance issue. No cloud verification.

### Native environment radiance SH projection

r188 SH basis/source and deprecated LightProbeGenerator compared; historical nonempty r187 `7e89746a687bb88271253698fa108b1dd59825d0` cube projection reviewed. Instead of copying the r188 empty probe, `project_environment_sh` computes order-2 radiance using native cube face convention (+X,-X,+Y,-Y,+Z,-Z), exact cube-texel solid-angle corner integral / lat-long strip solid angle and texel-center basis quadrature, linear color conversion, compensated f64 RGB sums, total 4π normalization and explicit authored-to-world quaternion rotation. Decoded equirectangular and cubemap only, work cap and sample count, signed finite linear HDR retained; no specular convolution or tone map. `LightProbe::from_environment` produces explicit independent radiance probe, existing irradiance evaluation performs cosine convolution once. Default Studio environment sampling unchanged, no #185 PMREM or GPU integration. No cloud checks.

- Native analytic order-2 SH rotation adapter: rotate the l=1 vector and l=2 symmetric traceless tensor (R Q Rᵀ) in f64 per RGB channel with the r188 basis ordering; l=0 unchanged, trace roundoff removed, coefficients stay in their bands. `SphericalHarmonics3::rotated/rotate` and `EnvironmentShProjection::rotated`, no texture re-read. Not an upstream JS direct method; compare against rotated-direction evaluation and direct projection locally. No cloud test.

### Native rational B-spline authoring (NURBS)

Pinned r188 `NURBSUtils.js`, `NURBSCurve.js`, `NURBSSurface.js`, `NURBSVolume.js` compared. Original f64 knot span and local Cox-de Boor derivative recurrence, homogeneous curve derivatives and binomial quotient recursion, weighted control points (including finite signed/zero weights when evaluated denominator is valid), normalized active domain or explicit knot index subrange, Curve3 adapter with analytic tangent, full tensor-product surface/volume point and first partials, surface mesh from analytic parameter normals and UV grid. Explicit degree≤16, bounded active controls and grid work, invalid knot multiplicity/support, singular weights/derivatives reject. `NURBSUtils` native checked 10 named utility functions. Native shape constructors are not delegated to a JS engine, no NURBS JSON constructor registration, exact upstream overload/serialization or differential parity yet. Local validation required.

- Native NURBSCurve standalone r188 JSON fields degree/knots/controlPoints/startKnot/endKnot/metadata, f64 authoring values and bounded checked parser, explicit default arc-length subdivision contract. Clamped equivalent repeated endpoint indices (source first/last) admitted. `CurveRecord3::Nurbs` integrates authored curve paths and generic curve deserialization (including supported extrude/tube record consumers) and analytic tangent dispatch. Unclamped invalid out-of-domain trim ranges and other subdivision settings reject. Local validation required; no arbitrary addon constructor reflection.

- All 14 r188 `CurveExtras.js` named native curves: GrannyKnot/Heart/Viviani/Knot/Helix, trefoil/torus/cinquefoil and polynomial knots, decorated torus 4a/4b/5a/5c. Source numerical defaults and parametric formulas retained, shared independent dual-number f64 evaluation yields analytic tangents with bounded secant at stationary/cusp points, finite/range validation, existing Curve3/arc-length/Tube APIs. Native struct constructors; not registered as arbitrary JS JSON constructors. Local validation required.

- Native extension to `ExtrudeGeometry`: closed Curve3 path sweep with no caps, periodic transported frames, per-contour arc-length U, path V, exact seam geometry and welded normals. Reference r188 Curve.computeFrenetFrames and TubeGeometry (not a claim that r188 ExtrudeGeometry exposes this mode). Self-intersection/offset topology changes remain outside this implementation.

- Native `VertexNormalsHelper`/`VertexTangentsHelper` snapshots with typed vertex tuple iteration (independent of index/draw range) and transactional update. World normals inverse transpose, tangents forward linear transform, normalized length, explicit affine world transform, no live JS object pointer. r188 `LightProbeHelper` is deprecated/no-op; not counted as implemented. Local validation required.

- Compared actual r188 ShapePath (not historical winding-only API), FontLoader and TextGeometry. `ShapePath::to_shapes_with_fill_rule` supports nested nonzero/evenodd occupancy transitions with strict sampled disjoint-boundary checks and retains original curves. Local typeface JSON `FontLoader`, `Font`, `TextGeometry`/options: m/l/q/b, original endpoint-first operation fields, bounded Unicode scalar glyph lookup, '?' fallback, line heights and r188 RTL/TB scalar ordering, extrusion defaults and cap/side groups. Explicit checked missing glyphs/invalid outlines/unsupported contour overlaps; no text shaping, kerning, Unicode bidi, platform font resolver, native TTF parser or included font assets. Local validation required.

- Native TTFLoader independent of the upstream JS opentype.js dependency, regular standalone TrueType sfnt only, compared [OpenType glyf](https://learn.microsoft.com/en-us/typography/opentype/spec/glyf), [cmap](https://learn.microsoft.com/en-us/typography/opentype/spec/cmap), loca/hmtx. Bounded table reads, cmap 4/12, simple on/off quadratic outlines with implied midpoints, composite affine/XY and actual outline point attachments, cycle/depth/work bounds, original consistent units/advances, optional reversal and selective Unicode glyph decode. Explicitly no hinting execution or variable/CFF/WOFF/TTC, phantom attachment, font shaping/rasterization. Native Font differs from r188 typeface JSON conversion/rounding units. Typeface JSON z closes contour. Local validation required.

- Font::to_typeface_json produces interoperable native design-unit typeface records from local glyph data, retaining floating coordinates without artificial 1000-unit rounding. Required native metrics and optional ascender, escaped Unicode glyph IDs, endpoint-first outlines with z. No unretained font metadata or hinting reconstruction. Local validation required.

- TTFLoader additionally admits local [WOFF 1.0](https://www.w3.org/TR/WOFF/) TrueType containers: aligned bounded directory/ranges, per-table original/zlib data and checksums, sfnt search header and head checksum adjustment. Metadata/private ranges bounded but not decoded. CFF flavor, WOFF2 and variable font remain explicit unsupported. Local validation required.

- r188 TextGeometry extrudePath analogue: multi-shape open path sweep, grouped and legacy geometry, plus native closed path option with side-only material groups. Text outlines use the explicit path and step count; depth not used, bevel rejected. Arbitrary sweep overlaps not resolved. Local validation required.

- Static TrueType glyph collection support from [OpenType TTC header/table directory](https://learn.microsoft.com/en-us/typography/opentype/spec/otff): checked v1/v2 face counts, ordered selection by actual index, directory and absolute table offsets (shared tables preserved), optional DSIG bounds, family name lookup without glyph decode. Explicit parse_face and parse_face_chars reuse cmap/glyf logic; parse/parse_chars require caller to select a TTC face. CFF/CFF2/variable and unsupported glyph arrangements remain independent gaps; no locale-index guesses or bundled system fonts. Local validation required.

- Original native CFF1 ordinary Type2 outline decoder referenced Adobe [TN 5176 CFF](https://adobe-type-tools.github.io/font-tech-notes/pdfs/5176.CFF.pdf), [TN 5177 Type 2](https://adobe-type-tools.github.io/font-tech-notes/pdfs/5177.Type2.pdf), and OpenType CFF. Bounded INDEX/DICT, CID FDArray/FDSelect 0/3, local/global subroutine bias/stack/recursion, line/curve/flex/implicit close and advisory stem/mask skipping, deterministic scalar stack arithmetic. Cmap/hmtx/shared face access retained, original cubic design outlines and common Top FontMatrix. OTTO/TTC/OTC/WOFF1 static CFF1 admitted. No PostScript/hint execution, random/seac/FD custom matrix/CFF2/variable support, exact font or shaping parity. Local validation pending. No bundled fonts.

- Native static KHR_materials_variants: r188 GLTFLoader lists extension plugin; compared ratified [Khronos variant specification](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Khronos/KHR_materials_variants), source blob 9c7517a6. GLB/JSON name list in authored index order and explicit selection, validate mapping/material/variant indices and uniqueness per primitive, use original default for absent/no matching mapping. Resolves material before ordinary typed/legacy loader (including authored maps), no resource resolver, live variant registry or round-trip export. More general variants behavior pending; local validation required.

- Pinned r188 GLTFLoader.js blob bff9db13 includes draft KHR_materials_diffuse_roughness and EXT_materials_bump; ratified specification not established. Explicit separate `*_with_r188_material_extensions` import/export opt-in, maps existing PhysicalParameters diffuseRoughnessFactor and bumpFactor defaults 0/1 and linear texture slots (UV and transforms retained); normal default unchanged and unsupported/unlit material states reject. Uses current native descriptors and CPU preview only, renderer parity/retroreflectivity and standardized interchange unclaimed. Local validation required.

- Native `decode_meshopt` compared [ratified EXT_meshopt_compression Appendix A/B](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Vendor/EXT_meshopt_compression) blob 0595ea72 and meshoptimizer f098fa61 codec boundary conventions. Independent scalar a0 deinterleaved delta blocks, e1 triangle FIFO, d1 dual-baseline index LEB and octahedral/quaternion/exponential postfilters. Bounded raw bytes/output, checked mode/header, tail and previous-index validity. No v1 attribute/new KHR codec or encode/SIMD claims; glTF document integration separate. Local validation required.

- EXT_meshopt_compression document integration: native decoder handles declared compressed bufferViews before existing accessor parsing, validates parent length/stride and source bounds/fallback constraints, missing required-extension placeholder buffers, bounded aggregate decoded storage. Original parent offset modulo four retained for ordinary component/vertex alignment. Caller supplies binary bytes; no external URI access, KHR_meshopt_compression/new vertex codecs or encoder/SIMD claim. Local validation required.

- Explicit `decode_meshopt_khr` and `MeshoptKhrFilter` for [KHR_meshopt_compression release candidate](https://github.com/KhronosGroup/glTF/tree/main/extensions/2.0/Khronos/KHR_meshopt_compression), blob 78bc55e3. Native a1 control headers and channel modes, exact per-lane 1-bit sentinel ordering, zero/literal, byte/u16 signed delta and u32 rotated XOR; COLOR YCoCg/alpha reconstruction in bounded integer math and a0 legacy compatibility. EXT decoder unchanged; not ratification or proven parity/encode/SIMD. Local validation required; RC document admission separate.

### First direct triangular surface Boolean arrangement (not SDF)

Original implementation referenced [Manifold architecture](https://github.com/elalish/manifold/wiki/Manifold-Library) and Zhou et al., Mesh Arrangements for Solid Geometry (2016). For bounded closed embedded oriented legacy triangle meshes, actual triangle-pair overlap constraints split source convex face fragments, including coplanar opposite edge curtains. Two-sided solid-angle occupancy selects union/intersection/difference boundary with deterministic same-surface owner; no voxel grid or distance-field reconstruction. Original unsplit triangles remain triangles, split convex fragments preserve geometry and interpolated per-corner UV0/normals/linear RGB plus per-face materials and explicit reversed-cutter override. Shared position registration is separate from corner attributes, near-but-distinct features rejected, boundary nodes conformed by inserting T-junctions before triangulation. Input/output directed-edge pair, vertex-link and volume checks plus bounded geometric pair/self-contact checks; nonmanifold, ambiguous classification, precision and limits return error, actual empty result returns None. Source-written only; no assertion of guaranteed exact predicates, arbitrary high-poly robust CSG, all coplanar/degenerate cases or typed custom attributes. Local acceptance required. Previous convex and approximate SDF APIs unchanged.

- Arrangement robustness continuation: adaptive determinant sign uses error-free f64 differences/sums/products for near-plane represented vertices and rejects unresolved tiny nonzero distances instead of silently flattening. Canonical order for repeated edge interpolation, identical pairwise contact/coplanar-overlap anchor coordinates attached to both faces before output boundary registration, additional constraint work budget. Improves shared position consistency, not exact intersection construction or arbitrary geometric proof. Local validation required.

- Direct Boolean corner provenance and `boolean_closed_typed_mesh` continuation: actual source operand/triangle/barycentric records retained separately from shared geometric node IDs. Matching typed UV0–3, RGBA, ordinary continuous custom channels and normalized scalar storage, tangent direction reorthogonalized to output normal and handedness reversed for cutter. Discrete integer IDs only admissible if constant across contributing vertices. Source material groups and cut override retained, known UV/color defaults when absent, explicit refusal of unsupported skin/morph/partial draws/material gaps/mismatched typed storage and input positions not losslessly f32-representable. No general exact-arithmetic CSG or tested arbitrary model parity. Local acceptance required.

### Real radius-dependent geometric visibility

Pinned r188 LightShadow.js blob 0e6f4539 and shadowmap_pars_fragment.glsl.js f1412efa (Vogel/texel radius) compared. CPU studio precomputes finite deterministic Vogel kernels per authored cast-shadow light from radius/map size and blurSamples; directional rays displaced on local receiver tangent plane using orthographic shadow-camera extent or caster bounds, point/spot/area use sampled finite source-disk rays with exact sampled endpoints. Blend fractional BVH visibility and shadow intensity; applies to PBR illumination and shadow-only mask. radius zero/single sample unchanged hard query. This is a CPU geometric adaptation (fixed deterministic samples and central BRDF), not Three.js hardware PCF/VSM/shadow-map parity. Aggregate budget tuning follows; no cloud image/test.

- CPU ray budget continuation: `StudioWorkLimits` and `StudioRenderResult`/per-view `StudioWorkReport`, actual ray and node/triangle work counts, clear certified taps and separate raster/visibility limits. Existing entrypoints use resolution/requested sample/caster-derived bounded caps; explicit work settings and distinct guard errors, no quiet sample reduction. AO deterministic f32 golden-angle coefficient calculations moved once per view, ray-family conservative root checks skip only provably clear samples (outward f64 bounds), any-hit repeated non-root slab test eliminated without changing visited-work count or nearest-hit behavior. 1024²×16 has 16.78M potential rays (not measured) and old 60M work gave ≈3.58 operations/ray before direct lights; new limits are larger but finite and scene-dependent, not a guaranteed rendering claim. Local verification required.

- Ray-work optimization: opaque depth/alpha prepass for views with real shadow/AO casters, stable winning triangle/piece ID per pixel; reuse the same raster calculations and shade only final opaque winners. Opaque linear primitives drawn once, old ortho first-wins/camera last-wins ties preserved, transparent sorting intact. Dedicated visibility sample count/cap and ordinary raster count remain distinct. Fixed sample quality unchanged; no-cloud performance or image claim.

- CPU preview defaults now use RGB-vector PBR Neutral at exposure 1 (preserves midtone chroma and compresses peaks), and the implicit light rig uses darker surroundings plus roughness-filtered anisotropic HDR softboxes and a rim strip rather than near-uniform reflected illumination. Explicit scene lights/maps remain authoritative; `StudioDisplaySettings::legacy()` selects the old tone curve and implicit rig. `three_default()` still selects r188 NoToneMapping. This is a proposed source-level visual improvement, not a tested match to Bevy PMREM or a measured fix for the reported gray image.

- Smooth-field meshing now generates per-vertex analytic shading normals for spheres/capsules/radial ellipsoids/boxes and propagates unnormalized gradients through selected hard Boolean branches and the exact polynomial smooth-min derivative. Existing grid positions, color interpolation and closed triangle topology preserved; undefined/tied/mesh-distance leaf or opposite geometric normal falls back to geometric normals. This should remove a source of grid-triangle faceting without increasing resolution, but silhouette faceting, sharp CSG seams, and field approximation remain. No cloud render/test; local compare previous fox and blended tree at same resolution.

- `Sdf::mesh_refined` adds explicit 1–12 safeguarded bracketed secant iterations for each canonical crossing edge, using the true nonlinear field inside a protected endpoint interval, retaining the best residual and original lattice topology. The old `mesh` path retains initial crossing positions. Shared edge cache, finite checks, closed mesh and orientation guard remain; overall refinement sample work bounded at 120M leaf equivalents, returns TooLarge instead of silently trimming the grid. Not adaptive meshing or proof of preserving all unresolved sub-cell features. Compare silhouette at equal cells locally; no cloud test.

- Mesh boundary Boolean broad phase uses a balanced f64 AABB hierarchy for input/output pair validation, opposing triangle candidates, and exact old surface ownership predicates. Aggregate bounds are expanded by the same tolerance; original narrow-phase triangle relation and opposite-face clipping order retained. Deterministic median split, explicit bounded build/visit/leaf work, no approximate primitive culling, no change to oriented solid-angle classification yet. This addresses poor work scaling when triangles are spatially separated; highly overlapping input still has quadratic worst-case and explicit limits. Source only; local exact old/new outputs and work counters required.

- Boolean fragment and shell classification now first queries two agreeing, numerically unambiguous independently directed signed ray crossing sums using the f64 BVH (exit +1/entry -1), after the original surface ownership check. Near-parallel projections, edge/vertex/near-start hits, differing counts, or non-{0,1} sums take the previous full compensated solid-angle classifier. AABB expansion and rejection margins use the existing tolerance; no arbitrary perturbation of source geometry. This is combinatorial winding for closed embedded oriented surfaces with conservative floating guards, not proof of exact arithmetic or all degeneracies. Local cross-check against old winding and complex concave/nested input required; no cloud test.

- Nonlegacy CPU previews prepare per-texture order-2 SH cosine irradiance once per render / shared four-view sheet, with one normalized diffuse BRDF factor and the existing world-to-texture rotation. Decoded up-to-131,072-texel environments use exact solid-angle weights with texel-center integration; larger textures use 64×128 equal-solid-angle stratified quadrature (tiny highlights may be missed). 4,194,304 total evaluations/256 unique textures hard preparation cap; original LegacyStudio five-tap diffuse stays for comparison. Specular roughness lobe remains five directional samples, no exact PMREM/GPU parity. Source only, local constant environment, directional HDR spots, rotation and diffuse energy comparison required.

- r188 source comparison: `utils/generateDFGLUT.js` blob 6bd72e6b; `lights_physical_pars_fragment.glsl.js` e241044c and `lights_fragment_begin.glsl.js`. Native process-local 16×16 DFG LUT is independently integrated with 4096 GGX NDF samples per cell, correlated Smith visibility and Schlick-independent scale/bias; f32 storage, slight energy-overshoot normalization and bilinear texel-center lookup. Nonlegacy CPU physical shading uses separately evaluated dielectric/metallic Fdez-Agüera multiscatter, dielectric energy removal from diffuse, Turquin-style direct specular compensation and DFG clearcoat environment response. Legacy rig/tone/energy retained. No upstream embedded LUT bytes, half-float quantized parity, direct diffuse/iridescence full parity, GPU prefilter, or visual verification. Local compare white furnace across roughness/view/metallic and material swatches against r188/Bevy.

- Compared r188 `envmap_physical_pars_fragment.glsl.js` blob d3d349fc (Filament anisotropic bent normal, roughness^4 reflection/normal mix, retro-reflection view direction) and physical direct diffuse `1-F`: nonlegacy CPU shading now uses bent reflection directions only for specular, directional lobe mixing for retro, separate coat direction, and two Schlick basis weights for the dielectric direct diffuse/EON lobe including authored non-unit F90. Legacy path retained; no renderer PMREM, texture mip or iridescence equivalence. DFG initialization remains lazy, first nonlegacy physical shading costs ~1.05M deterministic integration samples, once per process, not paid by simple geometric/basic paths. No cloud test.
