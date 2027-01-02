//! Portable, CPU-independent procedural mesh and scene data.
//!
//! Right-handed coordinates, Y up, radians, and linear RGB. Geometry constructors
//! use familiar Three.js names and argument order; Rust owns nodes after insertion.
//! See the crate README for the supported subset and differences.

#![forbid(unsafe_code)]

mod arena;
mod attributes;
mod buffer_json;
mod instanced_geometry_record;
mod geometry_asset_record;
mod interleaved_asset_record;
mod r188_constants;
mod bc_decode;
mod cameras;
mod camera_utils;
mod addon_utils;
mod debug_helpers;
mod color_style;
mod core;
mod convex;
mod curves;
mod curve_records;
mod dds;
mod fog;
mod exporters;
mod obj_scene_export;
mod geometry;
mod geometry_extended;
mod glb;
mod helpers;
mod hdr;
mod ies;
mod import;
mod json;
mod ktx;
mod lut;
mod pcd;
mod xyz;
mod vox;
mod mtl;
mod geometry_utils;
mod geometry_compression;
mod surface_sampler;
mod hull;
mod parametric;
mod decal;
mod jpeg_decode;
mod jpeg_encode;
mod exr;
mod exr_export;
mod zlib_encode;
mod lights;
mod loaders;
mod local_file_response;
mod local_asset_handlers;
mod encoded_image;
mod bitmap_image;
mod materials;
mod material_texture_record;
mod math;
mod mesh_cut;
mod mesh_cut_cap;
mod mesh_text_import;
mod stl_color;
mod math_extended;
mod math_ops;
mod math_foundations;
mod procedural_paths;
mod uv_debug;
mod arena_culling;
mod light_probe_grid;
mod sun_shadow_layout;
mod curve_records2;
mod wide_line_geometry;
mod volume_data;
mod impostor_atlas_layout;
mod shadow_mesh_projection;
mod helper_state;
mod scene_optimizer;
mod uniforms_lib;
mod gyroscope;
pub use gyroscope::Gyroscope;
pub use uniforms_lib::{UniformsLib,UniformPreset,UniformPresetSet,UniformPresetValue};
pub use scene_optimizer::SceneOptimizer;
pub use helper_state::ArrowHelperState;
pub use shadow_mesh_projection::ShadowMeshProjection;
pub use impostor_atlas_layout::{ImpostorAtlasLayout,ImpostorAtlasOptions,ImpostorView};
pub use volume_data::{Volume,VolumeAxis,VolumeScalar,VolumeSlice};
pub use wide_line_geometry::{WideLineBuffers,WideLineGeometry,WideLinePairBuffer,WideLineSegmentsGeometry,WireframeGeometry2};
pub use curve_records2::{CurveRecord2,CurvePathRecord2};
pub use sun_shadow_layout::{SunShadowCascade,SunShadowCascadeLayout};
pub use light_probe_grid::LightProbeGrid;
pub use arena_culling::FrustumCullBounds;
pub use uv_debug::{UVsDebug,UvDebugFace,UvDebugLabel,UvDebugLabelKind,UvDebugLayout};
pub use procedural_paths::GeometryUtils;
mod math_adapters;
mod vector_ops;
mod objects;
mod morph_objects;
mod png;
mod png_decode;
mod ply;
mod primitives;
mod primitive_groups;
mod runtime;
mod scene;
mod scene_utils;
mod selection_box;
mod sdf;
mod shape;
mod studio;
mod tone_mapping;
mod environment_sh;
mod svg;
mod svg_path_data;
mod spatial;
mod spatial_shapes;
mod noise;
mod mikk_triangles;
mod modifiers;
mod nurbs;
mod curve_extras;
mod simplify;
mod color_addons;
mod textures;
mod texture_json;
mod texture_asset_record;
mod local_asset_library;
mod tga;
mod tiff;
mod three_json;
mod three_json_records;
mod targets;
mod utils;
mod texture_format_size;
mod texture_fit_apply;
mod image_data_url;

pub use arena::{SceneArena,NodeId,ArenaError,ArenaWorldSnapshot,ArenaWorldTransform};
pub use attributes::{AttributeError, AttributeScalar, BufferUsage, UpdateRange, BufferAttribute, AttributeData, InterleavedBuffer, InterleavedBufferAttribute, InstancedBufferAttribute, InstancedInterleavedBuffer, GeometryAttributes, BufferGeometryData, GeometryGroup, DrawRange, WireframeIndexData, Float16, Uint8Clamped, Float32BufferAttribute, Float16BufferAttribute, Uint32BufferAttribute, Int32BufferAttribute, Uint16BufferAttribute, Int16BufferAttribute, Uint8BufferAttribute, Int8BufferAttribute, Uint8ClampedBufferAttribute, InstancedBufferGeometry};
pub use geometry_asset_record::GeometryAssetRecord;
pub use interleaved_asset_record::InterleavedAssetRecord;
pub use r188_constants::{R188NumericConstant,R188StringConstant};
pub use instanced_geometry_record::{InstanceAttributeRecord,InstancedGeometryRecord};
pub use buffer_json::{BufferJsonScalar,InterleavedJsonRecord};
pub use cameras::{ArrayCamera, Camera, CameraNode, CubeCamera, OrthographicCamera, PerspectiveCamera, StereoCamera, ViewOffset};
pub use curve_records::{CurveRecord3,CurvePathRecord3};
pub use curves::{ArcLengthTable, Curve, Curve2, Curve3, Curve3Ext, FrenetFrames, CurveError, CurvePoint, CurvePath, CurvePath2, CurvePath3, LineCurve, LineCurve3, QuadraticBezierCurve, QuadraticBezierCurve3, CubicBezierCurve, CubicBezierCurve3, EllipseCurve, ArcCurve, SplineCurve, ShapePath};
pub use convex::{ConvexError,ConvexClipPlane,ConvexFaceStyle,ConvexSolid,ConvexMesh};
pub use core::{Intersection, Layers, NodePath, RayCameraFrame, RaycastError, Raycaster};
pub use dds::{DDSLoader,DdsError,DdsFormat,DdsKind,DdsAlphaMode,DdsData,DdsTexture};
pub use obj_scene_export::ObjSceneExportOptions;
pub use exporters::{AssetExportError,GLTFExporter,GltfExportOptions,GltfOutput,OBJExporter,STLExporter};
pub use fog::{Fog, FogExp2, FogMode};
pub use geometry::{Bounds, BufferGeometry, GeometryError, GeometryReport};
pub use geometry_compression::{GeometryCompressionUtils,GeometryCompressionError,QuantizedVertexAttribute,NormalEncoding,CompressedNormals};
pub use scene_utils::SceneUtils;
pub use camera_utils::CameraUtils;
pub use addon_utils::{SortUtils,halton,halton_sequence,BoxLineGeometry};
pub use math_foundations::{ColorSpaceInfo,ColorTransfer,ProperEulerOrder,R188SeededRandom};
pub use debug_helpers::{OctreeHelper,RectAreaLightHelper};
pub use selection_box::{SelectionBox,SelectionHit};
pub use geometry_extended::{LineGeometry, WireframeGeometry, EdgesGeometry, PolyhedronGeometry, ShapeGeometry};
pub use glb::{GltfSceneInput,export_glb_scenes,export_gltf_json_scenes,GltfContainerOptions,GltfTextureEncoding,export_glb_with_options,export_gltf_json_with_options,export_glb, export_gltf_json, export_glb_with_gpu_instances, export_gltf_json_with_gpu_instances, export_typed_instanced_glb, export_typed_instanced_gltf_json, GltfDocument, ExportError,export_glb_with_r188_material_extensions,export_gltf_json_with_r188_material_extensions};
pub use hdr::{HDRLoader,RGBELoader};
pub use helpers::{ArrowHelper,AxesHelper,Box3Helper,BoxHelper,CameraHelper,GridHelper,PlaneHelper,PolarGridHelper,SphereHelper,DirectionalLightHelper,HemisphereLightHelper,PointLightHelper,SpotLightHelper,VertexNormalsHelper,VertexTangentsHelper};
pub use ies::{IESLoader,IesError,IesVersion,IesHorizontalSymmetry,IesMetadata,IesProfile,IES_TILT_SAMPLES,IES_TWIST_SAMPLES};
pub use exr_export::{EXRExporter,ExrExportOptions,ExrOutputType,encode_exr_texture};
pub use exr::{EXRLoader,ExrError,ExrCompression,ExrLineOrder,ExrStorage,ExrWindow,ExrAttribute,ExrChannelData,ExrChannel,ExrImage,decode_exr_texture};
pub use jpeg_encode::{encode_jpeg_gray8,encode_jpeg_rgb8,encode_jpeg_rgba8,JpegEncodeOptions,JpegSubsampling};
pub use jpeg_decode::decode_jpeg_texture;
pub use decal::{DecalGeometry,DecalError};
pub use parametric::{ParametricGeometry,ParametricOptions,ParametricFunctions,ParametricPoint};
pub use hull::{ConvexHull,ConvexGeometry,HullFace};
pub use surface_sampler::{MeshSurfaceSampler,SurfaceSample};
pub use geometry_utils::{TangentSpaceGenerator,AngleWeightedTangentSpace,compute_tangent_space_with,compute_corner_tangents,compute_mikk_tspace_tangents,InterleavedAttributes,interleave_attributes,deinterleave_attribute,deinterleave_geometry,compute_morphed_attributes,to_creased_normals,GeometryMergeGroups,TriangleDrawMode,merge_attributes,merge_geometries,merge_geometry_data,deep_clone_attribute,remap_attribute,estimate_bytes_used,merge_vertices,merge_groups,to_triangles_draw_mode};
pub use mtl::{MTLLoader,MaterialCreator,MtlDocument,MtlMaterial,MtlMap,MtlMapKind,MtlOptions,MtlError};
pub use vox::{VOXLoader,VoxDocument,VoxModel,VoxVoxel,VoxPalette,VoxError};
pub use xyz::XYZLoader;
pub use pcd::{PCDLoader,PcdData,PcdError,PcdEncoding};
pub use lut::{LUTCubeLoader,LUT3dlLoader,LUTImageLoader,Lut3D,LutStorage};
pub use ktx::{KTXLoader,KTX2Loader,KTX2Exporter,Ktx2Data,Ktx2Supercompression,KtxData,KtxError,KtxFormat,KtxKind,KtxLevel};
pub use import::{GltfSceneBundle,import_glb_scene_bundle,import_gltf_json_scene_bundle,import_glb, import_glb_with_images, import_gltf_json,import_gltf_json_with_resources,import_typed_instanced_glb,import_typed_instanced_gltf_json,GltfImageInput, ImportError,glb_material_variant_names,gltf_json_material_variant_names,import_glb_with_material_variant,import_glb_with_material_variant_and_images,import_gltf_json_with_material_variant,import_glb_with_r188_material_extensions,import_gltf_json_with_r188_material_extensions,import_glb_with_options,import_gltf_json_with_options,GltfImportOptions,GltfAssetInfo,GltfSceneInfo,GltfSceneCatalog,glb_scene_catalog,gltf_json_scene_catalog};
pub use lights::{
    AmbientLight, DirectionalLight, EnvironmentLight, HemisphereLight, Light, LightKind, PointLight,IESSpotLight,ProjectorLight,ShadowParameters,ShadowMapType,SpotProjection,
    SpotLight, RectAreaLight, LightProbe, LightShadow, DirectionalLightShadow, PointLightShadow, SpotLightShadow,
};
pub use bitmap_image::{BitmapAlphaMode,BitmapRegion,BitmapOptions,EncodedBitmapLoader};
pub use encoded_image::{EncodedImageFormat,EncodedImageLoader,HDRCubeTextureLoader,HdrCubeDataType};
pub use local_asset_handlers::{LocalAssetMatch,LocalAssetHandlerId,LocalAssetHandlerRegistry};
pub use local_file_response::{FileResponseType,FileResponseLoader,LocalFileResponse,LocalJsonDocument,LocalJsonView,LocalJsonKind};
pub use loaders::{Cache,Loader,LoaderError,LoadingManager,LoadingTicket,LoadingProgress,LoadingEvent,LoadingEventKind,FileLoader,GLTFLoader,OBJLoader,STLLoader,BufferGeometryLoader,MaterialLoader,ObjectLoader,RawImageLayout,ImageLoader,ImageBitmapLoader,PngImageLoader,TextureLoader,DataTextureLoader,CubeTextureLoader,CompressedTextureLoader};
pub use materials::{ShaderPrecision,MaterialUserValue,NormalMapType,WireframeCap,WireframeJoin,MaterialPatch, Material, MaterialModel, MaterialOptions, MaterialTextures, MaterialSide, Blending, BlendEquation, BlendFactor, DepthFunction, StencilOperation, PhysicalParameters, DepthPacking, UniformValue, ShaderParameters, MeshBasicMaterial, MeshLambertMaterial, MeshPhongMaterial, MeshToonMaterial, MeshNormalMaterial, MeshDepthMaterial, MeshDistanceMaterial, MeshMatcapMaterial, LineBasicMaterial, LineDashedMaterial, PointsMaterial, SpriteMaterial, ShadowMaterial, ShaderMaterial, RawShaderMaterial};
pub use math_ops::OrderedEuler;
pub use mesh_text_import::{ObjDocument,ObjPart,ObjMixedDocument,ObjAuxPart,ObjAuxPrimitive,ObjRecordRef,StlAsciiDocument,StlSolidRange};
pub use mesh_cut::{split_closed_mesh,MeshCutError,MeshCutPlane,MeshCutOptions,MeshCutPart,MeshCutResult};
pub use math::{Color, Euler, Quaternion, Vector2, Vector3};
pub use morph_objects::{LineTopology,StaticMorphState,TypedLine,TypedPoints};
pub use objects::{TypedInstancedMesh,AdditionalObject, MeshPrimitive, MultiMesh, TypedMesh, BatchedMesh, BatchInstance, BatchDraw, BatchDrawList, BatchDrawOrder, BatchDrawRun, ClippingGroup, Line, LineLoop, LineSegments, LineObject, LOD, Lod, LodLevel, ObjectError, Points, PointsGeometry, Sprite};
pub use math_extended::{Box2, Box3, ClipSpace, ColorManagement, ColorSpace, Cylindrical, EulerOrder, Frustum, FrustumArray, Line3, MathError, MathUtils, Matrix2, Matrix3, Matrix4, Plane, Ray, Sphere, Spherical, SphericalHarmonics3, Triangle, Vector4};
pub use ply::{PLYError,PLYFormat,PLYLoader,PLYExportOptions,PLYExporter,PlyReadOptions,PlyPrimitive,PlyTypedData,PlyColorEncoding,PlyTypedExportOptions,PlySceneAttributePolicy,PlySceneOptions};
pub use png_decode::{encode_png_rgba8,encode_png_rgba8_compressed,decode_png_texture};
pub use primitives::{
    BoxGeometry, CapsuleGeometry, CatmullRomCurve3, CatmullRomType, CircleGeometry, ConeGeometry, CylinderGeometry,
    DodecahedronGeometry, IcosahedronGeometry, LatheGeometry, OctahedronGeometry, PlaneGeometry,
    RingGeometry, RoundedBoxGeometry, SphereGeometry, TetrahedronGeometry, TorusGeometry,
    TorusKnotGeometry, TubeGeometry,
};
pub use runtime::{Clock,Timer,EventDispatcher,ListenerId,RuntimeError,Uniform,UniformUsage,UniformsGroup,UniformsUtils};
pub use scene::{
    AmbientOcclusion, Group, InstancedMesh, Mesh, MeshPhysicalMaterial, MeshStandardMaterial, Node, Object3D, Scene,
};
pub use sdf::{FieldSample, Sdf, SdfError};
pub use shape::{ExtrudeGeometry, ExtrudeOptions, Path, Shape, ShapePoints, ShapeFillRule};
pub use three_json::{export_three_json,export_three_json_with_resources,export_three_json_with_asset_library,ThreeJsonError};
pub use targets::{RenderTarget,RenderTarget3D,ArrayRenderTarget,CubeRenderTarget,TargetKind,TargetOptions,PixelRect};
pub use tga::{TGALoader,TgaError};
pub use texture_asset_record::TextureAssetRecord;
pub use local_asset_library::{LocalAssetLibrary,LocalAssetExportOptions};
pub use textures::{TexturePatch,CanvasTexture, CompressedArrayTexture, CompressedCubeTexture, CompressedMip, CompressedTexture, CubeDepthTexture, CubeTexture, Data3DTexture, DataArrayTexture, DataTexture, DepthTexture, ExternalTexture, ExternalTextureKind, FramebufferTexture, HTMLTexture, PixelFormat, Source, SourceData, TexelData, Texture, TextureError, TextureFilter, TextureImage, TextureMipChain,TextureMipKind, TextureMapping, TextureSource, VideoFrameTexture, VideoTexture, Wrapping};
pub use image_data_url::ImageDataUrlEncoding;
pub use texture_format_size::{ThreeTextureFormat,ThreeTextureType};
pub use utils::{UtilsError,DataUtils,ShapeUtils,PixelChannels,ImageUtils,TextureFit,TextureLayout,TextureUtils,LoaderUtils};
pub use spatial::{TriangleBvh,SpatialHit,SpatialClosestPoint,Octree,OctreeOptions};
pub use svg::{SVGLoader,SvgError,SvgDocument,SvgPath,SvgFillRule,SvgFilledShape,SvgLineJoin,SvgLineCap,SvgStrokeStyle,SvgStrokedGeometry};
pub use studio::{
    inspect_studio, render_camera, render_four_views, render_four_views_with_settings, render_studio,
    render_studio_with_settings, render_studio_with_display, render_camera_with_display, render_four_views_with_display, StudioDisplaySettings, StudioError, StudioImage, StudioReport, StudioSettings,
    StudioView,
    StudioWorkLimits,StudioBudgetKind,StudioWorkReport,StudioRenderResult,render_studio_with_work_limits,render_camera_with_work_limits,render_four_views_with_work_limits,
};

/// Reproducible integer-based random sequence (SplitMix64).
#[derive(Clone, Debug)]
pub struct SeededRandom(u64);
impl SeededRandom {
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    /// Uniformly spaced values in [0, 1), using 24 significant bits.
    pub fn next_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 * (1.0 / 16_777_216.0)
    }
}

pub use spatial_shapes::{OBB,Capsule};

pub use noise::{ImprovedNoise,SimplexNoise};
pub use color_addons::{ColorConverter,ColorMapStop,ColorMapKeyword,ColorUtils,Lut};

pub use mikk_triangles::MikkTriangleTangentSpace;
pub use geometry_utils::{compute_tangent_space_for_uv,compute_mikk_triangle_tangents,compute_material_mikk_triangle_tangents};

pub use modifiers::{TessellateModifier,TessellationResult,EdgeSplitModifier};

pub use simplify::{SimplifyModifier,SimplificationResult};

pub use tiff::{TIFFLoader,TiffImage,TiffMetadata,TiffByteOrder,TiffContainer,TiffCompression,TiffPhotometric,TiffSampleFormat,TiffStorage,TiffError};

pub use stl_color::{StlNormalPolicy,StlColorMode,StlFormat,StlReadOptions,StlTypedData,StlMagicsOptions};

pub use tone_mapping::{ToneMapping,ToneMappingSettings};

pub use environment_sh::{EnvironmentShOptions,EnvironmentShError,EnvironmentShProjection,project_environment_sh};

pub use nurbs::{NURBSCurve,NURBSSurface,NURBSVolume,NURBSUtils,NurbsAxis,NurbsBasis,NurbsControlPoint,NurbsEvaluation,NurbsError,NurbsPoint,NurbsHomogeneousPoint};

pub use curve_extras::{GrannyKnot,KnotCurve,HelixCurve,HeartCurve,VivianiCurve,TrefoilKnot,TorusKnot,CinquefoilKnot,TrefoilPolynomialKnot,FigureEightPolynomialKnot,DecoratedTorusKnot4a,DecoratedTorusKnot4b,DecoratedTorusKnot5a,DecoratedTorusKnot5c};

mod font;
pub use font::{Font,FontLoader,FontError,FontDirection,TypefaceGlyph,TextGeometry,TextGeometryOptions,TTFLoader};

mod meshopt_decode;
pub use meshopt_decode::{MeshoptMode,MeshoptFilter,MeshoptError,decode_meshopt,MeshoptKhrFilter,decode_meshopt_khr};

mod mesh_boolean_predicates;
mod mesh_boolean;
pub use mesh_boolean::{boolean_closed_mesh,MeshBooleanOperation,MeshBooleanOptions,MeshBooleanResult,MeshBooleanStats,MeshBooleanError,MeshBooleanOperand,MeshBooleanCorner};

mod mesh_boolean_typed;
pub use mesh_boolean_typed::{boolean_closed_typed_mesh,TypedMeshBooleanResult};

mod loft_geometry; pub use loft_geometry::{LoftGeometry,LoftOptions};
mod teapot_geometry; pub use teapot_geometry::{TeapotGeometry,TeapotOptions};
mod curve_modifier; pub use curve_modifier::{Flow,InstancedFlow,FlowError,FlowSplineTexture,FlowUniforms,modify_vertex_shader as flow_modify_vertex_shader,CURVE_FLOW_CHANNELS,CURVE_FLOW_TEXTURE_WIDTH,CURVE_FLOW_TEXTURE_HEIGHT};
mod color_spaces; pub use color_spaces::{ColorSpaceImpl,ColorSpaceRegistry,ColorSpaceError,ToneMappingMode,WorkingColorSpaceConfig,OutputColorSpaceConfig,srgb_to_linear_r188,linear_to_srgb_r188,NO_COLOR_SPACE,SRGB_COLOR_SPACE,LINEAR_SRGB_COLOR_SPACE,DISPLAY_P3_COLOR_SPACE,LINEAR_DISPLAY_P3_COLOR_SPACE,LINEAR_REC2020_COLOR_SPACE,EXTENDED_SRGB_COLOR_SPACE,SRGB_COLOR_SPACE_IMPL,LINEAR_SRGB_COLOR_SPACE_IMPL,DISPLAY_P3_COLOR_SPACE_IMPL,LINEAR_DISPLAY_P3_COLOR_SPACE_IMPL,LINEAR_REC2020_COLOR_SPACE_IMPL,EXTENDED_SRGB_COLOR_SPACE_IMPL};
mod decal_vertex; pub use decal_vertex::DecalVertex;
mod convex_hull_graph; pub use convex_hull_graph::{ConvexHullGraph,ConvexHullFace,ConvexHullHalfEdge};
mod octree_collision; pub use octree_collision::{OctreeTriangleHit,OctreeCollision};
