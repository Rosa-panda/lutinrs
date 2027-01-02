# r188 static asset and texture source comparison

Upstream is [mrdoob/three.js r188, ef8cc6431ec0caea30aa9326dcf5d55d83f77391](https://github.com/mrdoob/three.js/tree/ef8cc6431ec0caea30aa9326dcf5d55d83f77391).
Each upstream path below is relative to that exact commit; the short blob
ID identifies the inspected file. This is a **source comparison**, not a
test report or a percentage of Three.js achieved. "Partial" means there
is actual relevant Rust code but not all class/property/behavior parity;
"missing" means no comparable ordinary feature was found; "local
specialist" means an unfinished deep implementation deliberately left to
local development; "gated" refers to animation #184 or native realtime
#185, and "host" is an intentional browser/network/device adapter
boundary. "Unreviewed" is not a claim of absence. The local crate uses
explicit bytes, owned values and caller-provided textures; host I/O,
JS callbacks/identity, arbitrary plugins and GPU work are not inferred
from matching names. No cloud compile/test was performed in these
source-only stages.

## Root barrel cross-check (Three.Core.js 458a9a84)

The pinned root exports 17 names from src/loaders (16 direct files), 18
names from src/textures (17 files including alias TextureSource/Source),
four relevant src/extras utility names, and five RenderTarget names.
The native root contains all 18 texture names and all four utility names;
this is name presence, not full behavior or platform equivalence.

- Loader names present (14): Loader, LoaderUtils, LoadingManager, Cache,
  BufferGeometryLoader, MaterialLoader, ObjectLoader, FileLoader,
  ImageLoader, ImageBitmapLoader, TextureLoader, DataTextureLoader,
  CubeTextureLoader, CompressedTextureLoader. AnimationLoader is #184,
  AudioLoader is outside this static asset slice; DefaultLoadingManager
  intentionally has no process-global JS singleton counterpart (owned
  LoadingManager with explicit caller scope).
- Texture names present: Texture, TextureSource, Source, DataTexture,
  DataArrayTexture, Data3DTexture, CompressedTexture, CompressedArrayTexture,
  CompressedCubeTexture, CubeTexture, DepthTexture, CubeDepthTexture,
  FramebufferTexture, VideoTexture, VideoFrameTexture, CanvasTexture,
  HTMLTexture, ExternalTexture. Native dimensions use Source::get_size;
  native image data is explicit SourceData, rather than replacing shared
  JavaScript object properties. Host/device/video/renderer classes remain
  partial descriptors, not equivalent acquisition/transfer implementations.
- Utilities present: DataUtils, ImageUtils, ShapeUtils, TextureUtils.
  Existing ShapeUtils area/is_clockwise/triangulate_shape are native
  geometry helpers (geometry algorithm validation belongs to local).
- RenderTarget/RenderTarget3D named entries exist and native
  ArrayRenderTarget/CubeRenderTarget represent CPU descriptor families.
  WebGLRenderTarget, WebGLArrayRenderTarget and WebGL3DRenderTarget are
  not claimed as real WebGL implementations or same-named native classes;
  GPU-backed target handling is #185.

## Core src/loaders (16 direct files, 3 nested node loaders)

| Pinned upstream source / blob | Concrete upstream public interface | Actual Rust equivalent | Status / remaining |
| --- | --- | --- | --- |
| `src/loaders/Loader.js` 9df79c7e | load, loadAsync, parse, setCache, abort, setPath, setResourcePath, setCrossOrigin, setWithCredentials, setRequestHeader, setPriority | `loaders.rs::Loader::{parse,load,load_cached}` with explicit bytes and manager | Partial; URL/fetch/credentials/async cancellation are host, not native file access. |
| `src/loaders/LoadingManager.js` de0b4876 | itemStart/itemEnd/itemError, onStart/onLoad/onProgress/onError, resolveURL/setURLModifier, addHandler/removeHandler/getHandler, abortController/abort | `LoadingManager::{item_start,item_end,item_error,progress,reset_progress}`, LoadingEvent/Ticket and LocalAssetHandlerRegistry::{add_handler,remove_handler,get_handler,load_for_key} | Partial; bounded lifecycle and typed local opaque-key parser registry, URL modifiers, RegExp and host cancellation intentionally absent. |
| `src/loaders/Cache.js` 24f19aa5 | enabled, files, add/get/remove/clear | `Cache::{enabled,add,get,remove,clear,with_byte_limit}` | Partial; local owned bounded Arc bytes, no global mutable singleton or JS File. |
| `src/loaders/FileLoader.js` 329989c1 | load, setResponseType, setMimeType, abort | `FileLoader::{parse,parse_response}`, FileResponseLoader::{parse,set_response_type}, LocalFileResponse/LocalJsonDocument | Partial local bytes, strict UTF-8 and bounded native JSON read-only view; host MIME charset, Blob/DOM and abort not implemented. |
| `src/loaders/LoaderUtils.js` b14c4869 | extractUrlBase, resolveURL | LoaderUtils::{extract_key_base,resolve_key,validate_key,decode_text} | Partial; actual bounded slash-separated in-memory keys, no URL or path resolution, traversal or external fetch. |
| `src/loaders/ImageLoader.js` 52d5c25a | load | `ImageLoader::parse` using RawImageLayout; decode_encoded and EncodedImageLoader with caller-selected PNG/JPEG/TGA/HDR/EXR | Partial; no browser image element or URL load. |
| `src/loaders/ImageBitmapLoader.js` 46e0772a | load, setOptions, abort | `ImageBitmapLoader` local-image adapter; EncodedBitmapLoader::{parse,set_options}, BitmapOptions::apply and EncodedImageLoader::parse_with_bitmap_options | Partial; actual native flipY/premultiply and positive crop, replace options; no browser bitmap, resize/filter or cancellation host. |
| `src/loaders/TextureLoader.js` d39279a1 | load | `TextureLoader::{parse,from_encoded}` | Partial; explicit raw or encoded image bytes, no browser load. |
| `src/loaders/CubeTextureLoader.js` 1294c52f | load | `CubeTextureLoader::{parse_faces,parse_png_faces,from_encoded_faces}` | Partial; six supplied faces, no URL fetch. |
| `src/loaders/DataTextureLoader.js` 78f349a2 | load, createDataTexture, internal _applyTexData | `DataTextureLoader::{parse,parse_png,from_encoded}` and TextureImage | Partial; admitted layouts/format-specific loaders, not JS subclass callback pipeline. |
| `src/loaders/CompressedTextureLoader.js` e5418920 | load | `CompressedTextureLoader::parse`; DDS/KTX local specifics | Partial; admitted compressed block records, no host or GPU upload. |
| `src/loaders/BufferGeometryLoader.js` 7fb0d706 | load, parse | `BufferGeometryLoader::{parse,parse_geometry_record,parse_instanced_record,parse_asset_record}`, InstanceAttributeRecord / InstancedGeometryRecord / GeometryAssetRecord | Partial; native typed/legacy data subset, independent instance-rate attributes, passive name/uuid/userData/boundingSphere adapter; native output repacks interleaved data, no arbitrary browser plugin or renderer. |
| `src/loaders/MaterialLoader.js` ad76b57a | load, parse, setTextures, createMaterialFromType, registerMaterial | `MaterialLoader::{parse,parse_with_textures,parse_with_registered_types}`, MeshStandardMaterial::to_three_json_record_with_textures | Partial; native explicit texture table, ordinary 27 slot UUID serialization and caller-owned exact typed standalone factory routing; no arbitrary dynamic/runtime material classes. |
| `src/loaders/ObjectLoader.js` 874eecbe | load/loadAsync, parse/parseAsync, registerGeometry, parseShapes/Geometries/Materials/Images/Textures/Object, parseSkeletons/Animations, bindSkeletons/bindLightTargets | `ObjectLoader::parse`, LocalAssetLibrary::{parse,export_native,texture_table,material_table}, Scene::to_three_json_with_resources / export_three_json_with_resources, three_json/three_json_records | Partial; native static scene subset and independent local images/textures/materials resource-only library. Animation/skeleton gated #184; nested ObjectLoader registry/async and all host image contracts not implemented; standalone BufferGeometryLoader::parse_record_with_registered_types exists. |
| `src/loaders/AnimationLoader.js` 04c1fefe | load, parse | No static asset equivalent | Gated #184. |
| `src/loaders/AudioLoader.js` 326e5f8d | Not inspected; audio host format outside this static geometry/texture comparison | None in this scope | Unreviewed/outside static asset scope. |
| `src/loaders/nodes/NodeLoader.js` 371319aa | Not reviewed at method level | No declared static asset equivalence in this slice | Unreviewed; node graph/realtime #185. |
| `src/loaders/nodes/NodeMaterialLoader.js` abb78d65 | Not reviewed at method level | No declared static asset equivalence in this slice | Unreviewed; node material graph/realtime #185. |
| `src/loaders/nodes/NodeObjectLoader.js` 3a92b2d7 | Not reviewed at method level | No declared static asset equivalence in this slice | Unreviewed; node object graph/realtime #185. |

## Core src/textures (17 upstream files)

| Pinned upstream source / blob | Concrete upstream public interface | Actual Rust equivalent | Status / remaining |
| --- | --- | --- | --- |
| `src/textures/Texture.js` 3a7a2397 | width/height/depth/image, updateMatrix, transformUv, addUpdateRange/clearUpdateRanges, clone/copy/setValues/toJSON, needsUpdate, needsPMREMUpdate, dispose | `Texture::{from_source,replace_source,update_matrix,transform_uv,add_update_range,clear_update_ranges,set_values,mark_needs_update,to_three_json}`, TextureAssetRecord, Clone, explicit CPU sampling/mips | Partial. Arc source ownership; no JS uuid/event/dispose callbacks, GPU sampler state/all format flags or PMREM lifecycle (#185). |
| `src/textures/TextureSource.js` 9bad929d | getSize, needsUpdate, toJSON; data/dataReady/version | `Source` alias `TextureSource::{get_size,mark_needs_update,to_three_json,to_three_json_encoded,from_three_json}`, SourceData | Partial; raw local typed and inline PNG/JPEG 2D/cube records, explicit data/version and ownership, no renderer-ready lifecycle or JS identity. |
| `src/textures/DataTexture.js` b75565c1 | constructor (data,width,height,format/type etc.) | `DataTexture` / TextureImage/PixelFormat/TexelData | Partial; bounded CPU values, native selected formats. |
| `src/textures/Data3DTexture.js` f6b7322a | constructor, copy, wrapR | `Data3DTexture`, Clone, `Texture::sample_volume` | Partial; owned source, no GPU upload or TS dim-format parity. |
| `src/textures/DataArrayTexture.js` 44a73c6c | constructor, copy, addLayerUpdate/clearLayerUpdates | `DataArrayTexture`, Clone, `Texture::sample_layer` | Partial; bounded add_layer_update/clear_layer_updates/pending_layer_updates metadata now present; native Clone snapshots the set, unlike JS copy. GPU upload #185. |
| `src/textures/CubeTexture.js` d6bf5b10 | constructor, images getter/setter | `CubeTexture`, SourceData::Cube, sample_cube/direction | Partial; native six-face source, no exact dynamic JS setter contract. |
| `src/textures/CubeDepthTexture.js` 2bb0bc05 | constructor, images | `CubeDepthTexture::new` | Partial; six owned CPU depth faces, comparison sampling #185. |
| `src/textures/DepthTexture.js` 7e516061 | constructor, copy, toJSON, compareFunction | `DepthTexture`, Texture source/JSON subset | Partial; GPU depth compare state #185. |
| `src/textures/CompressedTexture.js` 4d3cba32 | constructor, mipmaps/image; flipY/generateMipmaps | `CompressedTexture`, CompressedMip, explicit format decode | Partial; admitted block formats only; GPU upload #185. |
| `src/textures/CompressedArrayTexture.js` 55c93e59 | constructor, copy, addLayerUpdate/clearLayerUpdates | `CompressedArrayTexture`, Clone | Partial; layer-dirty metadata and actual mip-depth bounds now present, native Clone snapshots the set; GPU consumption #185. |
| `src/textures/CompressedCubeTexture.js` ecafe098 | constructor, cube image/mips | `CompressedCubeTexture` | Partial; native compressed cube data, not all GPU formats. |
| `src/textures/FramebufferTexture.js` 7380dfdb | constructor, copy | `FramebufferTexture` external descriptor | Gated/partial descriptor; no actual framebuffer capture #185. |
| `src/textures/ExternalTexture.js` 7965e62b | constructor, copy | `ExternalTexture`/ExternalTextureKind | Host/gated descriptor, no native GPU external resource binding. |
| `src/textures/CanvasTexture.js` 81e9976b | constructor(canvas) | `CanvasTexture` native supplied external/source descriptor | Host/partial; no browser canvas acquisition. |
| `src/textures/HTMLTexture.js` 864e9f9c | constructor, dispose | `HTMLTexture` external descriptor | Host/gated; no HTML DOM or disposal events. |
| `src/textures/VideoTexture.js` 43b67926 | constructor, clone, update, dispose | `VideoTexture` external descriptor | Host/gated; no video element acquisition, frame callback or GPU transfer. |
| `src/textures/VideoFrameTexture.js` be7fc1f9 | constructor, update, clone, setFrame | `VideoFrameTexture` external descriptor | Host/gated; no browser frame acquisition. |

## Reviewed ordinary src/extras image/data utilities

| Pinned upstream source / blob | Concrete upstream methods | Rust equivalent | Status |
| --- | --- | --- | --- |
| `src/extras/DataUtils.js` c9dd0cff | toHalfFloat/fromHalfFloat | `DataUtils::{to_half_float,from_half_float,to_half_float_ieee}` | Actual native IEEE binary16 decode, saturating encoder and explicit IEEE encoder. Partial parity: native ties-to-even differs from source truncation; no redundant utility needed. |
| `src/extras/ImageUtils.js` b59f6d2f | getDataURL/sRGBToLinear | `ImageUtils::{get_data_url,decode_data_url,srgb_to_linear,srgb8_to_linear,linear_to_srgb8}`, ImageDataUrlEncoding | Partial: actual local PNG/JPEG data URL from native U8 grayscale/RGB/RGBA, no canvas. Color conversion explicitly preserves alpha and returns linear f32 in native packed path rather than JS byte rounding/every-component behavior. |
| `src/extras/TextureUtils.js` 592431dc | contain, cover, fill, getByteLength | TextureUtils::{contain,cover,fill,contain_texture,cover_texture,fill_texture,get_byte_length,get_byte_length_for_three_format,get_byte_length_for_three_constants}, TextureFit::apply_to_texture, TextureLayout/ThreeTextureFormat/ThreeTextureType | Partial; actual native 2D UV descriptor repeat/offset mutation, pure UV fit and checked r188 byte layouts; no browser mutation or backend support claim. |

## Reviewed ordinary static addons

| Pinned upstream source / blob | Concrete upstream class / methods | Actual Rust equivalent | Status / remaining |
| --- | --- | --- | --- |
| `examples/jsm/loaders/GLTFLoader.js` bff9db13 | load, parse/parseAsync, register/unregister, setDRACOLoader/setKTX2Loader/setMeshoptDecoder; selected/default scene, dependencies, asset, scenes | `GLTFLoader`, import_glb/import_gltf_json, indexed caller resources, GltfSceneCatalog/ImportOptions, parse_glb_with_options/parse_json_with_options, GltfSceneBundle and parse_glb_scene_bundle/parse_json_scene_bundle, material variants, meshopt | Partial; this stage adds static multi-scene selection, local GLB sidecars/unknown-chunk container handling and zero-filled unbacked accessor rows. Shared live all-scenes result/custom plugins, Draco and BasisU transcoder local specialist; animations/skins #184; no browser I/O. |
| `examples/jsm/exporters/GLTFExporter.js` 0e39f519 | parse/parseAsync, register/unregister, setTextureUtils | `GLTFExporter::{parse,parse_with_container_options,parse_scenes,parse_scenes_with_container_options}`, export_glb/export_gltf_json, export_glb_scenes/export_gltf_json_scenes, typed instancing and PBR maps | Partial; native sync static subset with named multi-scene root lists and optional default index. GLTFExporter class applies actual original visibility/TRS/texture-size/binary options to named multi-scene inputs using a shared Writer. Plugin/runtime compressed-texture processing not claimed; animation #184. |
| `examples/jsm/loaders/OBJLoader.js` 15217d67 | load, setMaterials, parse, material creation of LineSegments/Points/Mesh | `OBJLoader::{parse_authoring,parse_mixed}`, ObjDocument/ObjMixedDocument::into_named_group, MtlDocument local explicit composition | Partial; native mixed scene now assembled in original object/record order. No browser loader, no unsupported freeform OBJ surfaces; explicit material slot API rather than mutable loader registry. |
| `examples/jsm/loaders/MTLLoader.js` 0f883136 | load, setMaterialOptions, parse; MaterialCreator create/preload/getIndex/getAsArray/getTextureParams/loadTexture | `MTLLoader::{parse,parse_creator,set_material_options}`, MaterialCreator::{create,preload,get_index,get_as_array,get_texture_params}, MtlDocument::{build_material,materials_for_obj,materials_for_mixed_obj,into_obj_group,into_mixed_obj_group} | Partial; supplied textures and ordered slots, no fetch/preload/cache registry; uncommon Wavefront variants explicitly unsupported. |
| `examples/jsm/exporters/OBJExporter.js` abcdb394 | parse | `OBJExporter::{parse,parse_mixed_document,parse_scene_mixed}`, ObjSceneExportOptions | Partial; actual native mixed Scene f/l/p world-space output and mixed authored record serialization, no implicit asset I/O; unsupported complex object families rejected. |
| `examples/jsm/loaders/PLYLoader.js` dc64f50f | load, setPropertyNameMapping/setCustomPropertyNameMapping, parse | `PLYLoader::{parse,parse_typed,set_property_name_mapping,set_custom_property_name_mapping}` | Partial; ASCII/binary endian typed subset; arbitrary nonrepresentable semantic conversion remains explicit. |
| `examples/jsm/exporters/PLYExporter.js` ebf4dcff | parse | `PLYExporter::{parse,parse_typed,parse_scene,parse_node}`, PlyTypedExportOptions/PlySceneOptions | Partial; actual native typed/mesh and points scene export with configured attribute selection, encodings and missing-attribute policy. |
| `examples/jsm/loaders/STLLoader.js` 757f8d9c | parse (ASCII/binary), load | `STLLoader::{parse,parse_ascii,parse_ascii_grouped,parse_auto}`, STL color path | Partial; native ASCII/binary and admitted colors; no host load. |
| `examples/jsm/exporters/STLExporter.js` 7408c96e | parse | `STLExporter::{parse,parse_geometry}` | Partial; explicit static transformed scene/geometry subset. |
| `examples/jsm/loaders/PCDLoader.js` 700382f5 | load, parse | `PCDLoader::parse`, PCDLoader.little_endian, PcdData::to_points, ASCII/binary/compressed encodings | Partial; native admitted field/encoding layouts, no URL load. |
| `examples/jsm/loaders/XYZLoader.js` de9097d3 | load, parse | XYZLoader::{parse,parse_text,parse_typed,parse_points} | Partial; bounded actual XYZ/XYZRGB point data, linear colors, no mismatched channel count, external URL or renderer. |
| `examples/jsm/loaders/VOXLoader.js` 3453d644 | load, parse, buildMesh, buildData3DTexture, deprecated VOXMesh/VOXData3DTexture | VOXLoader::parse, VoxModel::{build_data_3d_texture,build_rgba_3d_texture,build_mesh_geometry,build_mesh}, VoxDocument::build_mesh, VoxPalette/VoxVoxel | Partial; bounded local 150/200 SIZE/XYZI/RGBA/PACK records, occupancy/color volumes and opaque greedy exterior mesh; graph transforms/material metadata/transparent mesh/palette remapping not implemented. |
| `examples/jsm/loaders/DDSLoader.js` 0a533dec | parse | `DDSLoader::{parse,parse_texture}`, DdsTexture::decode_mip | Partial; bounded admitted formats/dimensions/mips, not all vendor compression. |
| `examples/jsm/loaders/KTXLoader.js` 498f1f69 | parse | `KTXLoader::{parse,parse_with_mipmaps}` | Partial; bounded KTX1 mip/block data and selected CPU decode. |
| `examples/jsm/loaders/KTX2Loader.js` efe760ee | parse/load, setTranscoderPath/setWorkerLimit, detectSupport/init/dispose | `KTX2Loader::parse`, Ktx2Data, None/Zlib supercompression | Partial; Basis/UASTC/ETC transcoder support is a local specialist gap, renderer support negotiation #185. |
| `examples/jsm/exporters/KTX2Exporter.js` f3e72e00 | parse | `KTX2Exporter::{parse,parse_image,parse_levels}` | Partial; new ordinary local U8 2D/3D base and explicit authored mip writer, matching admitted native reader formats with DFD. Float/half, Basis/GPU readback remain specialist/gated. |
| `examples/jsm/loaders/DRACOLoader.js` 84a2a813 | parse/load, decodeDracoFile/decodeGeometry, decoder config/path/worker/preload/dispose | No native Draco codec; meshopt is a different implemented format | Local specialist missing; do not claim meshopt substitutes Draco. |
| `examples/jsm/exporters/DRACOExporter.js` f8a2a86e | parse/parseAsync | No native Draco encoder | Local specialist missing. |
| `examples/jsm/loaders/HDRLoader.js` 087b4c5c / `RGBELoader.js` 4dc5748d | parse, setDataType; RGBELoader alias | `HDRLoader::{parse,parse_texture,parse_environment}`, RGBELoader alias | Partial; native admitted Radiance formats/representation, not exact dynamic setDataType API. |
| `examples/jsm/loaders/IESLoader.js` 15dc1522 | load, parse | IESLoader::{parse,parse_profile,parse_text}, IesProfile::{sample_candela,sample_normalized,to_texture} | Partial existing local photometric profile/texture conversion; no host loading or GPU integration. |
| `examples/jsm/loaders/HDRCubeTextureLoader.js` 4c9fd7c0 | load, setDataType | `HDRCubeTextureLoader::{parse_faces,set_data_type,data_type}`, HdrCubeDataType | Partial; six explicit floating linear HDR faces, linear filtering, no mips; native f32 default, half-float explicitly unsupported, no host/GPU/prefilter. |
| `examples/jsm/loaders/EXRLoader.js` a71e8821 | parse, setDataType/setOutputFormat/setPart | `EXRLoader::parse`, ExrImage/channel data, decode_exr_texture | Partial; admitted scanline formats, multipart and unsupported compression/feature handling local specialist. |
| `examples/jsm/exporters/EXRExporter.js` 0027a99a | parse | `EXRExporter::{parse,parse_image}`, encode_exr_texture | Partial; native admitted scanline encoding, no arbitrary render-target readback. |
| `examples/jsm/loaders/TGALoader.js` 8ce01aca | parse | `TGALoader::{parse,parse_texture,parse_texture_with_color_space}` | Partial; checked native formats, no host load. |
| `examples/jsm/loaders/FontLoader.js` 3c2e3798 | load, parse; Font.generateShapes | `FontLoader::parse`, Font::{generate_shapes,generate_shapes_sampled}, native outline assets | Partial; native outline/typeface/SFNT subset, shaping/variation/CFF support not inferred as full. |
| `examples/jsm/loaders/TTFLoader.js` baa0e68b | constructor reversed, load, parse | TTFLoader::{parse,parse_chars,parse_face,parse_face_chars,parse_typeface_json}, Font::to_typeface_json | Partial; existing native static glyf/CFF1 SFNT/TTC/OTC/WOFF1 source subset, explicit local typeface JSON conversion now possible. No variable font, shaping/hints or fabricated original source metadata. |
| `examples/jsm/loaders/SVGLoader.js` a392995f | parse, createFillMaterial/createStrokeMaterial/createShapes, getStrokeStyle, pointsToStroke/pointsToStrokeWithBuffers | `SVGLoader::{parse,parse_path_data,create_fill_material,create_stroke_material,get_stroke_style,points_to_stroke,points_to_stroke_with_buffers}`, SvgPath/SvgDocument stroked_geometries | Partial; solid stroke metadata, ordinary simple centerline geometry and fill/stroke material helpers now present. Overlap union, advanced joins/contours, dashed/non-scaling/gradient and browser integration explicitly not complete. |
| `examples/jsm/loaders/LUTCubeLoader.js` deadbb93 / `LUT3dlLoader.js` 7143e0b9 | parse/load, setType | `LUTCubeLoader,LUT3dlLoader::{parse,set_type}`, Lut3D | Partial; native table data and trilinear sampling, explicit source. |
| `examples/jsm/loaders/LUTImageLoader.js` b8dd2669 | load, parse; image strip to 3D LUT | `LUTImageLoader::{parse,parse_image,parse_texture_3d,parse_png,parse_jpeg,set_flip}`, Lut3D | Partial; new local RGBA8 volume and horizontal/vertical RGB(A)8 strip packing, no canvas/browser color conversion; explicit native source-row flip, exact browser canvas flip quirks not claimed. |

Other static addons on the exact upstream tree, **not reviewed at method
level in this slice**: 3MFLoader, ColladaLoader, FBXLoader, LDrawLoader,
MaterialXLoader, USDLoader/USDZLoader/USDZExporter, VRMLLoader,
and GLTFGaussianSplatLoaderExtension. These are not
represented as complete or automatically claimed absent. Complex codec,
multi-format scene import, browser/media integration and proprietary or
native-backend semantics should be assigned deliberately rather than
silently stubbed. The complete [direct 53 loader + 8 exporter addon inventory](R188_ASSET_DIRECT_INVENTORY.md) gives exact source blob and explicit status for each direct file; recursive addon and node export inventory remains separate.

## Next ordinary gaps (not all to be filled by one phase)

1. Decoded image-strip LUT loader now present (see latest additions); local orientation/format validation pending.
2. Ordinary native solid SVG stroke geometry/material surface now present; exact overlap/complex path handling is a local specialist gap.
3. Basic explicit KTX2 static writer now present (raw U8 subset), without Basis transcode
   or GPU readback. Array texture layer-dirty descriptor operations now present; GPU consumption remains gated.
4. More complete static scene/material data contract only where actual
   source comparison identifies missing behavior; avoid duplicating
   already-implemented meshopt, sparse, PBR textures or OBJ triangulation.
5. Draco/Basis, full SVG styles, host/device integrations, animation and
   realtime remain explicit specialist/gated work, not scope claims.

## Latest source-only additions

- GLB scene catalog/indexed selection, explicit local buffer resources,
  bounded unknown chunks and minVersion check: see GLTF_STATIC.md.
- GLTFLoader class exposes the same selected options/catalog. Accessors
  without a base bufferView now use the existing zero-row path even
  without sparse data (upstream GLTFLoader.loadAccessor initializes a
  zero typed array); no extra base allocation.
- ObjMixedDocument::into_named_group retains authored record order and
  groups for triangles, LineSegments and Points. Caller-provided material
  slots are adapted to primitive-specific models with color/opacity/common
  options; converted line material uses no mesh texture slots as in
  upstream, converted point material retains diffuse sprite map, size 10
  for named MTL or 1 for unnamed default. Native existing line/point
  materials are retained, with vertex-color flag based on actual data.
  MtlDocument::materials_for_mixed_obj / into_mixed_obj_group bind local
  texture inputs; no filename resolution. Limits and duplicate/missing
  record references explicitly checked. Local integration validation
  remains pending; no claim render parity or cloud execution.

- LUTImageLoader.js (b8dd2669): native direct red-fastest packed RGBA8, horizontal N²×N and vertical N×N² RGB(A)8 strips, byte-exact RGBA/opaque RGB and explicit source-row flip. Outputs uniform-domain Lut3D or owned Data3DTexture with no-color-space sampling, clamp axes, linear filters, no mips. PNG/JPEG decode via admitted native bytes, no implicit canvas/I/O. No arbitrary square grids, higher bit depths, browser color conversion or canvas transform quirks claimed.

- KTX2Exporter.js (f3e72e00): native static uncompressed U8 2D/3D source or explicitly authored mip levels. Standard explicit VkFormat, Khronos basic DFD with correct color/alpha channel qualifiers, writer metadata, checked level index/LCM alignment/smallest-mip-first layout and unchanged raw texels. Supported R/RG linear and RGB/RGBA linear/sRGB (RGB is a native explicit-format extension). No implicit mip generation, transforms, GPU readback, Basis/supercompression encoding, half/F32 or unsupported color spaces. Source-only; local external-reader roundtrip pending.

- SVGLoader.js (a392995f): ordinary solid stroke style and material helpers, centerline stroke meshes with miter/bevel/round joins and butt/square/round caps, arclength UV, reflected transform winding, and explicit caller buffer adapter. XML stroke attributes now retained beside fills. Reject self-crossing centerlines/reversal/tight segments/dashes/non-scaling/gradient; no overlap union or full CSS/browser behavior. Source-only, local visual and geometry validation pending.

- Native encoded image interface: dimensions come from existing PNG/JPEG/TGA/Radiance HDR/EXR subset decoders, caller selects format and color space. Image, texture, data texture and all six cube faces can be created from local bytes without RawImageLayout; cube faces require identical square size/channel/scalar storage and bounded aggregate bytes. No async URL loading, browser bitmap/ICC conversion, codec-profile additions or GPU upload. Decoder-specific limitations remain.

- MTL MaterialCreator local counterpart: validated authored names/index order, lazy cached immutable native material Arcs, atomic preload, ordered arrays and parsed texture parameter queries over explicitly supplied texture maps. No browser URL resolution, native external loads or JavaScript subclass callback pipeline.

- HDRCubeTextureLoader.js (4c9fd7c0): local six-face Radiance HDR decoding retains linear f32 radiance, texture uses LinearSrgb and linear filtering, no mip generation. Explicit set_data_type rejects unsupported half-float (r188 browser default). No PMREM, GPU or external fetch.

- GLTFExporter.js (0e39f519) processInputAsync/processSceneAsync support input Scene arrays and scene names. Native export_glb_scenes/export_gltf_json_scenes accept independent named Scene references, optional selected scene index and shared Writer resource tables. Old single-scene path delegates with index 0/no name for compatibility. No JS object identity sharing, standalone Object3D-array wrapping, animation, browser plugin or GLTFExporter class multi-scene options claimed.

- GLTFLoader whole static asset scene collection: GltfSceneBundle retains original catalog plus actual scene values in order. GLB/JSON dedicated bundle functions resolve source buffers and meshopt once, reuse one native Reader/texture cache, reset visited node identity per scene and bound aggregate node instances/resources. Explicit selected-scene API unchanged, cannot pass scene_index to bundle. No shared JS object identity, animation, skin or host/plugin loading.

- BufferGeometryLoader.js (7fb0d706): explicit native InstancedGeometryRecord decodes ordinary and instanced packed/interleaved attribute records separately. MeshPerAttribute is retained with checked row/capacity semantics, instanceCount clamps against available instance channels; original vertex-rate descriptor still validates separately. JSON output uses native packed typed instance records, not shared interleaved identity. GPU upload/draw and morph animation gated; old BufferGeometryLoader.parse_instanced remains the existing vertex-only interface.

- ImageUtils.getDataURL (b59f6d2f) implemented with existing native encoders and bounded base64 output. Requires explicit U8 image/channel layout and encoded color interpretation; PNG retains RGBA, JPEG rejects nonopaque alpha rather than silently composite. No host canvas, external URL, new codec or implicit HDR quantization.

- LoadingManager.js (de0b4876) addHandler/removeHandler/getHandler counterpart is LocalAssetHandlerRegistry<T>: explicitly supplied local Rust parser, bounded exact/suffix opaque identifiers, first-match registered order, stable removable handles and existing manager terminal event dispatch. No URL/path resolution, regex execution, external script or host fetching. MaterialLoader.js registerMaterial and ObjectLoader.js registerGeometry have separate standalone native exact class routing through MaterialLoader::parse_with_registered_types and BufferGeometryLoader::parse_record_with_registered_types (native typed returned descriptors); no dynamic nested ObjectLoader registration or renderer class execution claimed.

- VOXLoader.js (3453d644) and [MagicaVoxel 2016 file format](https://github.com/ephtracy/voxel-model/blob/master/MagicaVoxel-file-format-vox.txt): native bounded chunk parser retains static model-local SIZE/XYZI/PACK/RGBA records and default palette reconstructed algorithmically, x-fastest occupancy volume following buildData3DTexture, extra sRGB RGBA palette volume. Reject duplicate/out-of-bounds cells, zero color index, malformed chunk sizes, remap/nested unsupported. Omitted flat graph/material chunks listed; no model-scene transformation, mesh generation, animation or host.

- TextureUtils.js (592431dc) / constants.js (90022f8d): actual numeric format/type cases in typed ThreeTextureFormat/ThreeTextureType, checked one-level scalar/packed/block and PVRTC minimum-size calculation. Reject zero dimensions, unknown codes, incompatible packed channels, float integer formats and non-power-of-two PVRTC instead of reproducing fractional/unchecked JS results. Alpha byte layout only; compressed lengths independent of known type. No mip/layer/row alignment, backend support, decode or GPU runtime.

- ImageBitmapLoader.js (46e0772a) setOptions replaces the previous record; source imageOrientation/premultiplyAlpha are pixel-stage rather than texture GPU options. Native EncodedBitmapLoader and BitmapOptions apply real decoded U8/U16/F32 crop (native extension), vertical row flip and explicit straight-to-associated alpha in supplied sample domain, preserving alpha. No implicit color-space conversion, host EXIF, browser resize/filter, async/cancel, or double texture upload transform.

- FileLoader.js (329989c1) setResponseType: native FileResponseLoader/parse_response support bytes, strict BOM-aware UTF-8, and bounded existing JSON tree with read-only kind/key/index/number/bool/text views. The original native FileLoader byte default remains; no browser Blob/document/MIME charset negotiation, external fetch or execution of parsed data.

- BufferGeometryLoader.js (7fb0d706) authored metadata: GeometryAssetRecord and BufferGeometryLoader::parse_asset_record retain optional UUID/name/userData and finite authored Sphere (including empty sentinel) without installing untrusted bound in runtime geometry. Explicit native recomputation remains separate. Legacy groups/drawcalls/offsets precedence, default omitted materialIndex zero, existing native group/range validation. Static serialization round trips passive fields; existing geometry structs and raw parsers unchanged.

- TextureSource.js (9bad929d) serializeImage chooses inline getDataURL for ordinary browser images. Native Source::from_three_json now additionally decodes exact local PNG/JPEG base64 text for 2D/cube faces, uses existing canonical base64 decoder and aggregate decoded budget, and conforms only to actual RGB/RGBA/opaque grayscale layouts (no alpha loss or implicit color conversion). Explicit to_three_json_encoded emits inline sources; old raw arrays retained. Noninline/external URL, unsupported codecs, incompatible layouts and existing renderer padding constraints remain rejected.

- TTFLoader.js (baa0e68b) parse returns a typeface conversion object. Native Font::to_typeface_json and TTFLoader::parse_typeface_json now export represented family/resolution/ascender/y bounds/underline thickness and original finite glyph advances/endpoint-first m/l/q/b plus explicit native z closures. Existing native font outline parser and FontLoader retained; absent original x bounds/descender/style/source metadata not fabricated, no font assets or shaping/decoder algorithm changes.

- Texture.js (3a7a2397) toJSON includes authored texture/source UUID and nonempty recursive userData. TextureAssetRecord standalone parser/writer retains the passive local JSON object, while the existing runtime Texture and ordinary Texture::from_three_json retain their previous strict behavior. Backend flags/texture source/type validation stay unchanged; no embedded ObjectLoader metadata integration, GPU or runtime execution.

- OBJExporter.js (abcdb394) parseMesh/parseLine/parsePoints: native parse_scene_mixed writes actual mixed Scene tree Mesh/MultiMesh/Group/uncolored legacy instances and Line/LineLoop/LineSegments/Points as world-space f/l/p with global offsets, existing affine normal/mirror handling, optional material labels, RGB and line UV. Connected chain/loop and point statements bounded. Unnamed material reset after named (unless labels omitted), nonopaque vertex alpha, point UV and complex typed/LOD/batched/clipping are explicit unsupported rather than silently lost. Old mesh-only parse and authored document path unchanged.

- VOXLoader.js buildMesh (3453d644) actual bounded native surface conversion: model occupancy masks, only opaque occupied-to-empty transitions, signed same-palette planar rectangle greedy merging, right-handed centered X,Z,-Y conversion, correct face normal and winding, linear vertex palette colors. VoxModel::build_data_3d_texture remains in raw voxel coordinates; nonopaque and empty native mesh, output/work limits explicit. No model-scene transform, external assets, Boolean or renderer. PCDLoader littleEndian and PLYExporter existing mesh/points options also verified in their source rows.

- GLTFExporter class multi-scene options now connected: parse_scenes/parse_scenes_with_container_options use the exact same native visibility/TRS/maxTextureSize preflight as single-scene parse, selecting binary/JSON and caller BIN identifier. Preparation borrows unchanged scenes or owns at most one transformed/filtered scene at a time, preserving shared original texture Arc identities for the Writer. Texture size is checked rather than resampled, unsupported semantics retained. Standalone Object3D-array wrapping, JS identity/animation/plugin hooks remain unimplemented.

- XYZLoader.js (de9097d3): native bounded XYZ/XYZRGB text point cloud, finite f32 coordinates and encoded 0..255 RGB to linear Color. Explicit reject mixed row layouts (source JS could create misaligned color array), malformed/empty/nonfinite/overlimit input. Expose PointsGeometry, typed no-index BufferGeometryData and native Points with vertex-color flag. No external source/render or active tests.

- TextureUtils.js contain/cover/fill actual descriptor mutation: existing pure fit mathematics now can be applied by TextureFit::apply_to_texture and contain_texture/cover_texture/fill_texture on an actual native 2D UV Texture. Only authored repeat/offset are changed; auto UV evaluation uses them, explicit stored matrix and other metadata remain untouched. No allocation/sampling/renderer/environment or PMREM behavior.

- ObjectLoader.js (874eecbe) parseImages/parseTextures/parseMaterials native offline counterpart: LocalAssetLibrary parses explicit resource-only metadata/images/textures/materials records, deduplicates referenced Source by UUID+format and stable texture Arc by UUID, accepts native local typed/inline images with aggregate source bytes bound, validates ordinary materials against actual texture table. Passive TextureAssetRecord userData and original image/material JSON/authored order remain available and can be written back. Unreferenced images checked as local record shapes only, not decoded. No scene graph execution, custom factories, shader/node classes or external resources.

- Material.js (1de86db6) actual toJSON texture map references: MeshStandardMaterial::to_three_json_record_with_textures appends all 27 source UUID field names, statically matched to the current native MaterialLoader 27 texture slot list. Explicit Arc identity table, unresolved or duplicate identity mapping rejected. Existing native scalar/options/recursive userData serializer reused on a temporary map-free clone; no runtime material/renderer mutation, shader uniform texture serialization, custom node or external resource access.

- Native offline asset write counterpart: LocalAssetLibrary::export_native takes explicit UUID→Arc<Source/Texture/Material> tables plus LocalAssetExportOptions (per-source raw/default or explicit inline PNG/JPEG, passive texture userData and metadata). Texture source IDs resolve by Arc identity, material map IDs use one shared 27-slot reference lookup prepared once; unknown/ambiguous registrations rejected. Deterministic UUID order, existing record validators and aggregate resource/output bounds retained. No dynamic scene, custom shader, external source resolution or file/network.

- Static Three scene document with native texture resources: export_three_json_with_resources / Scene::to_three_json_with_resources combine explicit Source/Texture image arrays and actual ordinary material-map UUID records in the existing Writer. Caller resource UUID collisions with one another or generated object/geometry/material IDs reject; no global registry. Existing plain scene export remains unchanged. Advanced scene state and standalone texture userData/root metadata options are still unsupported at the scene entry (offline resource library preserves them separately). No external resource resolution or runtime shader/scene execution.

- Object3D.js (c89eecba) isScene branch writes background color or texture UUID and non-render-target environment texture UUID. The existing native ObjectLoader already reads those static references. Explicit Scene::to_three_json_with_resources now emits registered background/environment texture UUIDs too, rejects unregistered handles and ambiguous simultaneous background color+texture. Plain export and nondefault intensity/rotation/blur, override/AO, render-target resource and PMREM/lighting behavior remain unchanged/unsupported as before.

- Scene.js pinned r188 `Scene.toJSON` / ObjectLoader static scene fields: native JSON now preserves the existing background/environment intensity, XYZ rotation and background blurriness values (finite, intensity ≥0, blur 0..1, non-XYZ order rejected). Defaults omitted in native output and restored on read; nested Scene metadata is not silently flattened. No changes to environment lighting, filtering, PMREM, or render-path semantics. Source-only; local verification pending.

- r188 `GLTFLoader.js` assignExtrasToUserData and `GLTFExporter.js` serializeUserData: ordinary glTF material extras object now round-trips the native recursive MaterialUserValue map using the same bounded JSON conversion as MaterialLoader. Existing reserved lutinrsPhysical sheen fields remain separate and cannot be shadowed; object extras are data-only, primitive extras ignored as r188, arrays explicitly unsupported. Object3D node metadata remains its existing string-only native contract, no animation or runtime plugin execution. Source-only; local verification pending.

- r188 GLTFLoader/Exporter node extras: ordinary top-level string members now populate the existing bounded Object3D.user_data string map, with conflicting legacy lutinrsObject.userData values rejected. Native export emits ordinary strings plus the legacy namespaced map for old readers. Reserved lutinrsObject/lutinrsLight keys remain only in the private user map, never shadow internal metadata. Non-string ordinary node extras are not represented by the native string-only model and are ignored (no lossless arbitrary JSON claim); material extras use their separate recursive contract. Bundle budget accounts final admitted string map. No new scene fields or plugin behavior; source-only, local verification pending.

- r188 ObjectLoader parseImages/parseTextures/parseMaterials resource composition: native `ObjectLoader::parse_with_asset_library(bytes, &library)` now consumes already parsed static LocalAssetLibrary texture/material UUID tables, reusing immutable texture/source Arcs and sharing parsed material values during scene parsing. Supplied IDs override same-type embedded records before decoding (the pre-existing texture override rule); duplicate declarations in each document still reject, references missing in both tables and document reject. Native scene material values remain owned copies, so later edits do not affect the library. Existing parse/parse_with_textures remain available. This is a native typed resource adapter, not JS registered dynamic constructors, host fetch, or shared mutable scene identity. Source-only; local validation pending.

- Source recheck: native GltfTextureEncoding::OpaqueSrgbJpeg(existing JpegEncodeOptions) already implements optional JPEG for opaque encoded sRGB-role textures with PNG fallback for alpha/data images; CompressedPng/default Png are present. Do not count these as missing or add duplicate export wrappers. No test or visual-quality claim.

- Native shared offline library reference writer: Scene::to_three_json_with_asset_library / export_three_json_with_asset_library emit static scene, geometry and owned material records with texture UUID references but omit images/textures arrays. They require known library Arc identities, reject ambiguous texture registration/cross-type UUID or generated UUID collision, and never re-encode shared pixels. The document is intentionally not a standalone Three.js JSON asset: supply that exact local library via ObjectLoader::parse_with_asset_library. Scene-owned material values remain inline (no name-based material aliasing). Full self-contained export remains unchanged, no dynamic execution/host resolution. Source-only; local verification pending.

- ImageBitmapLoader.setOptions / browser createImageBitmap resizeWidth/resizeHeight: native BitmapOptions::apply_resized and EncodedBitmapLoader::parse_resized add explicit bounded nearest-pixel resize after existing crop/flip/alpha steps. One requested dimension preserves integer-rounded positive aspect ratio, both optional dimensions keep size, U8/U16/F32 selected texels and alpha copied exactly in sample domain, max 16,777,216 output texels before allocation. Existing public option record and parse behavior unchanged. Not browser resizeQuality/antialiased filtering, host color management, PMREM or GPU sampling; source-only, local validation pending.

First-round static asset source delivery, accurate outstanding families and local validation checklist: [R188_ASSET_HANDOFF.md](R188_ASSET_HANDOFF.md). This is not a completeness percentage or test result.

- EXRLoader.js pinned r188 setupDecoder/setOutputFormat: native EXRLoader::parse_texture_format and ExrImage::to_texture_format now provide F32 Red/RG/RGBA projection from admitted existing channels. RGB(A)→Red/RG selects actual R/G; Y→RG repeats Y as upstream shouldExpand. Explicit ExrImage::to_texture_red/to_texture_rg use caller-named raw channels, require real full-length samples, bounded allocation. Existing default RGBA/Y+A behavior retained; the new format entry rejects Y/RY/BY chroma conversion (raw explicit projection still possible), no half-output storage/multipart/codec/PMREM changes. Source-only, local validation pending.

- ObjectLoader.bindLightTargets source recheck: native Writer already emits the target Object3D as a sibling in a Group with referenced UUID for static directional/spot lighting, and ObjectLoader targets/walk already precollect real authored world positions, invert the light parent transform and store native target value. Static UUID target placement exists; no live JS target-object ownership or synchronization claim. No duplicate implementation.

- Native procedural asset library constructor: LocalAssetLibrary::from_native reuses export_native raw-record validation and passive JSON parsing, validates static TextureAssetRecord/material records against the caller's original Source/Texture tables, then retains exact supplied Texture/Material Arcs rather than decoding another image or replacing resource identity. Source/texture/image/material UUID collision or pointer mismatch rejects; explicit lossy/encoded source options rejected (passive metadata allowed). Serializes/parses raw JSON records once and retains them for export; no claim of zero allocation/serialization, material hex quantization remains on disk. Enables procedural Scene values to immediately use to_three_json_with_asset_library without Arc mismatch. Existing parse/export behavior unchanged; source-only, local validation pending.
