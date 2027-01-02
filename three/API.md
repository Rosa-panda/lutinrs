# Native crate API index

Consumer import path: `lutinrs_three`. A Cargo dependency uses **lutinrs-three**. [API.json](API.json) is a machine-readable inventory of the actual crate-root Rust names declared by [src/lib.rs](src/lib.rs), not a claim of exact r188 behavior or compiled API completeness. All later code-only stages require local compilation and validation.

## approximate field modeling

`lutinrs_three::FieldSample` — [src/sdf.rs](src/sdf.rs#L29)  
`lutinrs_three::Sdf` — [src/sdf.rs](src/sdf.rs#L48)  
`lutinrs_three::SdfError` — [src/sdf.rs](src/sdf.rs#L8)

## bounded convex CSG

`lutinrs_three::ConvexClipPlane` — [src/convex.rs](src/convex.rs#L65)  
`lutinrs_three::ConvexError` — [src/convex.rs](src/convex.rs#L41)  
`lutinrs_three::ConvexFaceStyle` — [src/convex.rs](src/convex.rs#L81)  
`lutinrs_three::ConvexMesh` — [src/convex.rs](src/convex.rs#L419)  
`lutinrs_three::ConvexSolid` — [src/convex.rs](src/convex.rs#L93)

## camera projection

`lutinrs_three::ArrayCamera` — [src/cameras.rs](src/cameras.rs#L197)  
`lutinrs_three::Camera` — [src/cameras.rs](src/cameras.rs#L23)  
`lutinrs_three::CameraNode` — [src/cameras.rs](src/cameras.rs#L219)  
`lutinrs_three::CubeCamera` — [src/cameras.rs](src/cameras.rs#L201)  
`lutinrs_three::OrthographicCamera` — [src/cameras.rs](src/cameras.rs#L143)  
`lutinrs_three::PerspectiveCamera` — [src/cameras.rs](src/cameras.rs#L85)  
`lutinrs_three::StereoCamera` — [src/cameras.rs](src/cameras.rs#L173)  
`lutinrs_three::ViewOffset` — [src/cameras.rs](src/cameras.rs#L8)

## CPU preview

`lutinrs_three::inspect_studio` — [src/studio.rs](src/studio.rs#L2696)  
`lutinrs_three::render_camera` — [src/studio.rs](src/studio.rs#L2806)  
`lutinrs_three::render_four_views` — [src/studio.rs](src/studio.rs#L2615)  
`lutinrs_three::render_four_views_with_settings` — [src/studio.rs](src/studio.rs#L2624)  
`lutinrs_three::render_studio` — [src/studio.rs](src/studio.rs#L2075)  
`lutinrs_three::render_studio_with_settings` — [src/studio.rs](src/studio.rs#L2084)  
`lutinrs_three::StudioError` — [src/studio.rs](src/studio.rs#L15)  
`lutinrs_three::StudioImage` — [src/studio.rs](src/studio.rs#L134)  
`lutinrs_three::StudioReport` — [src/studio.rs](src/studio.rs#L2690)  
`lutinrs_three::StudioSettings` — [src/studio.rs](src/studio.rs#L101)  
`lutinrs_three::StudioView` — [src/studio.rs](src/studio.rs#L89)

## CPU target descriptors

`lutinrs_three::ArrayRenderTarget` — [src/targets.rs](src/targets.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::CubeRenderTarget` — [src/targets.rs](src/targets.rs#L61) (data/selected CPU operations; backend not implied)  
`lutinrs_three::PixelRect` — [src/targets.rs](src/targets.rs#L12)  
`lutinrs_three::RenderTarget` — [src/targets.rs](src/targets.rs#L16) (data/selected CPU operations; backend not implied)  
`lutinrs_three::RenderTarget3D` — [src/targets.rs](src/targets.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::TargetKind` — [src/targets.rs](src/targets.rs#L14) (data/selected CPU operations; backend not implied)  
`lutinrs_three::TargetOptions` — [src/targets.rs](src/targets.rs#L9) (data/selected CPU operations; backend not implied)

## curve/path geometry

`lutinrs_three::CurvePathRecord3` — [src/curve_records.rs](src/curve_records.rs#L73)  
`lutinrs_three::CurveRecord3` — [src/curve_records.rs](src/curve_records.rs#L20)  
`lutinrs_three::ArcLengthTable` — [src/curves.rs](src/curves.rs#L71)  
`lutinrs_three::ArcCurve` — [src/curves.rs](src/curves.rs#L157)  
`lutinrs_three::CubicBezierCurve` — [src/curves.rs](src/curves.rs#L132)  
`lutinrs_three::CubicBezierCurve3` — [src/curves.rs](src/curves.rs#L133)  
`lutinrs_three::Curve` — [src/curves.rs](src/curves.rs#L32)  
`lutinrs_three::Curve2` — [src/curves.rs](src/curves.rs#L97)  
`lutinrs_three::Curve3` — [src/curves.rs](src/curves.rs#L99)  
`lutinrs_three::Curve3Ext` — [src/curves.rs](src/curves.rs#L267)  
`lutinrs_three::CurveError` — [src/curves.rs](src/curves.rs#L8)  
`lutinrs_three::CurvePath` — [src/curves.rs](src/curves.rs#L181)  
`lutinrs_three::CurvePath2` — [src/curves.rs](src/curves.rs#L228)  
`lutinrs_three::CurvePath3` — [src/curves.rs](src/curves.rs#L229)  
`lutinrs_three::CurvePoint` — [src/curves.rs](src/curves.rs#L12)  
`lutinrs_three::EllipseCurve` — [src/curves.rs](src/curves.rs#L136)  
`lutinrs_three::FrenetFrames` — [src/curves.rs](src/curves.rs#L266)  
`lutinrs_three::LineCurve` — [src/curves.rs](src/curves.rs#L110)  
`lutinrs_three::LineCurve3` — [src/curves.rs](src/curves.rs#L111)  
`lutinrs_three::QuadraticBezierCurve` — [src/curves.rs](src/curves.rs#L120)  
`lutinrs_three::QuadraticBezierCurve3` — [src/curves.rs](src/curves.rs#L121)  
`lutinrs_three::ShapePath` — [src/curves.rs](src/curves.rs#L234)  
`lutinrs_three::SplineCurve` — [src/curves.rs](src/curves.rs#L162)

## event/time/uniform data

`lutinrs_three::Clock` — [src/runtime.rs](src/runtime.rs#L38)  
`lutinrs_three::EventDispatcher` — [src/runtime.rs](src/runtime.rs#L15)  
`lutinrs_three::ListenerId` — [src/runtime.rs](src/runtime.rs#L11)  
`lutinrs_three::RuntimeError` — [src/runtime.rs](src/runtime.rs#L7)  
`lutinrs_three::Timer` — [src/runtime.rs](src/runtime.rs#L55)  
`lutinrs_three::Uniform` — [src/runtime.rs](src/runtime.rs#L76) (data/selected CPU operations; backend not implied)  
`lutinrs_three::UniformsGroup` — [src/runtime.rs](src/runtime.rs#L83) (data/selected CPU operations; backend not implied)  
`lutinrs_three::UniformUsage` — [src/runtime.rs](src/runtime.rs#L79) (data/selected CPU operations; backend not implied)

## geometry generators

`lutinrs_three::EdgesGeometry` — [src/geometry_extended.rs](src/geometry_extended.rs#L93)  
`lutinrs_three::LineGeometry` — [src/geometry_extended.rs](src/geometry_extended.rs#L28)  
`lutinrs_three::PolyhedronGeometry` — [src/geometry_extended.rs](src/geometry_extended.rs#L139)  
`lutinrs_three::ShapeGeometry` — [src/geometry_extended.rs](src/geometry_extended.rs#L228)  
`lutinrs_three::WireframeGeometry` — [src/geometry_extended.rs](src/geometry_extended.rs#L65)

## light data

`lutinrs_three::SpotProjection` — [src/lights.rs](src/lights.rs#L42)  
`lutinrs_three::ShadowMapType` — [src/lights.rs](src/lights.rs#L26)  
`lutinrs_three::ShadowParameters` — [src/lights.rs](src/lights.rs#L32)  
`lutinrs_three::ProjectorLight` — [src/lights.rs](src/lights.rs)  
`lutinrs_three::IESSpotLight` — [src/lights.rs](src/lights.rs)  
`lutinrs_three::AmbientLight` — [src/lights.rs](src/lights.rs)  
`lutinrs_three::DirectionalLight` — [src/lights.rs](src/lights.rs)  
`lutinrs_three::DirectionalLightShadow` — [src/lights.rs](src/lights.rs#L355) (data/selected CPU operations; backend not implied)  
`lutinrs_three::EnvironmentLight` — [src/lights.rs](src/lights.rs)  
`lutinrs_three::HemisphereLight` — [src/lights.rs](src/lights.rs)  
`lutinrs_three::Light` — [src/lights.rs](src/lights.rs#L47)  
`lutinrs_three::LightKind` — [src/lights.rs](src/lights.rs#L11)  
`lutinrs_three::LightProbe` — [src/lights.rs](src/lights.rs#L324)  
`lutinrs_three::LightShadow` — [src/lights.rs](src/lights.rs#L336) (data/selected CPU operations; backend not implied)  
`lutinrs_three::PointLight` — [src/lights.rs](src/lights.rs)  
`lutinrs_three::PointLightShadow` — [src/lights.rs](src/lights.rs#L372) (data/selected CPU operations; backend not implied)  
`lutinrs_three::RectAreaLight` — [src/lights.rs](src/lights.rs#L298)  
`lutinrs_three::SpotLight` — [src/lights.rs](src/lights.rs)  
`lutinrs_three::SpotLightShadow` — [src/lights.rs](src/lights.rs#L362) (data/selected CPU operations; backend not implied)

## local asset export

`lutinrs_three::AssetExportError` — [src/exporters.rs](src/exporters.rs#L7)  
`lutinrs_three::GLTFExporter` — [src/exporters.rs](src/exporters.rs#L23)  
`lutinrs_three::GltfExportOptions` — [src/exporters.rs](src/exporters.rs#L16)  
`lutinrs_three::GltfOutput` — [src/exporters.rs](src/exporters.rs#L22)  
`lutinrs_three::OBJExporter` — [src/exporters.rs](src/exporters.rs#L119)  
`lutinrs_three::STLExporter` — [src/exporters.rs](src/exporters.rs#L153)

## local asset parsing

`lutinrs_three::IES_TWIST_SAMPLES` — [src/ies.rs](src/ies.rs#L13)  
`lutinrs_three::IES_TILT_SAMPLES` — [src/ies.rs](src/ies.rs#L11)  
`lutinrs_three::IesProfile` — [src/ies.rs](src/ies.rs#L48)  
`lutinrs_three::IesMetadata` — [src/ies.rs](src/ies.rs#L33)  
`lutinrs_three::IesHorizontalSymmetry` — [src/ies.rs](src/ies.rs#L29)  
`lutinrs_three::IesVersion` — [src/ies.rs](src/ies.rs#L27)  
`lutinrs_three::IesError` — [src/ies.rs](src/ies.rs#L16)  
`lutinrs_three::IESLoader` — [src/ies.rs](src/ies.rs#L149)  
`lutinrs_three::StlSolidRange` — [src/mesh_text_import.rs](src/mesh_text_import.rs#L69)  
`lutinrs_three::StlAsciiDocument` — [src/mesh_text_import.rs](src/mesh_text_import.rs#L73)  
`lutinrs_three::ObjPart` — [src/mesh_text_import.rs](src/mesh_text_import.rs#L233)  
`lutinrs_three::ObjDocument` — [src/mesh_text_import.rs](src/mesh_text_import.rs#L238)  
`lutinrs_three::BufferGeometryLoader` — [src/loaders.rs](src/loaders.rs#L375)  
`lutinrs_three::Cache` — [src/loaders.rs](src/loaders.rs#L37)  
`lutinrs_three::CompressedTextureLoader` — [src/loaders.rs](src/loaders.rs#L905)  
`lutinrs_three::CubeTextureLoader` — [src/loaders.rs](src/loaders.rs#L887)  
`lutinrs_three::DataTextureLoader` — [src/loaders.rs](src/loaders.rs#L881)  
`lutinrs_three::FileLoader` — [src/loaders.rs](src/loaders.rs#L154)  
`lutinrs_three::GLTFLoader` — [src/loaders.rs](src/loaders.rs#L179)  
`lutinrs_three::ImageBitmapLoader` — [src/loaders.rs](src/loaders.rs#L871)  
`lutinrs_three::ImageLoader` — [src/loaders.rs](src/loaders.rs#L866)  
`lutinrs_three::Loader` — [src/loaders.rs](src/loaders.rs#L129)  
`lutinrs_three::LoaderError` — [src/loaders.rs](src/loaders.rs#L15)  
`lutinrs_three::LoadingEvent` — [src/loaders.rs](src/loaders.rs#L79)  
`lutinrs_three::LoadingEventKind` — [src/loaders.rs](src/loaders.rs#L77)  
`lutinrs_three::LoadingManager` — [src/loaders.rs](src/loaders.rs#L90)  
`lutinrs_three::LoadingProgress` — [src/loaders.rs](src/loaders.rs#L70)  
`lutinrs_three::LoadingTicket` — [src/loaders.rs](src/loaders.rs#L68)  
`lutinrs_three::MaterialLoader` — [src/loaders.rs](src/loaders.rs#L421)  
`lutinrs_three::ObjectLoader` — [src/loaders.rs](src/loaders.rs#L551)  
`lutinrs_three::OBJLoader` — [src/loaders.rs](src/loaders.rs#L232)  
`lutinrs_three::PngImageLoader` — [src/loaders.rs](src/loaders.rs#L926)  
`lutinrs_three::RawImageLayout` — [src/loaders.rs](src/loaders.rs#L856)  
`lutinrs_three::STLLoader` — [src/loaders.rs](src/loaders.rs#L299)  
`lutinrs_three::TextureLoader` — [src/loaders.rs](src/loaders.rs#L872)

## local PLY assets

`lutinrs_three::PLYError` — [src/ply.rs](src/ply.rs#L18)  
`lutinrs_three::PLYExporter` — [src/ply.rs](src/ply.rs#L272)  
`lutinrs_three::PLYExportOptions` — [src/ply.rs](src/ply.rs#L265)  
`lutinrs_three::PLYFormat` — [src/ply.rs](src/ply.rs#L16)  
`lutinrs_three::PLYLoader` — [src/ply.rs](src/ply.rs#L210)

## local PNG

`lutinrs_three::decode_png_texture` — [src/png_decode.rs](src/png_decode.rs#L154)  
`lutinrs_three::encode_png_rgba8` — [src/png_decode.rs](src/png_decode.rs#L8)

## material data and CPU-supported variants

`lutinrs_three::WireframeJoin` — [src/materials.rs](src/materials.rs#L24)  
`lutinrs_three::WireframeCap` — [src/materials.rs](src/materials.rs#L22)  
`lutinrs_three::NormalMapType` — [src/materials.rs](src/materials.rs#L20)  
`lutinrs_three::MaterialPatch` — [src/materials.rs](src/materials.rs#L84)  
`lutinrs_three::BlendEquation` — [src/materials.rs](src/materials.rs#L14)  
`lutinrs_three::BlendFactor` — [src/materials.rs](src/materials.rs#L16)  
`lutinrs_three::Blending` — [src/materials.rs](src/materials.rs#L10)  
`lutinrs_three::DepthFunction` — [src/materials.rs](src/materials.rs#L12)  
`lutinrs_three::DepthPacking` — [src/materials.rs](src/materials.rs#L69)  
`lutinrs_three::LineBasicMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::LineDashedMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::Material` — [src/materials.rs](src/materials.rs#L153)  
`lutinrs_three::MaterialModel` — [src/materials.rs](src/materials.rs#L75)  
`lutinrs_three::MaterialOptions` — [src/materials.rs](src/materials.rs#L26)  
`lutinrs_three::MaterialSide` — [src/materials.rs](src/materials.rs#L8)  
`lutinrs_three::MaterialTextures` — [src/materials.rs](src/materials.rs#L41)  
`lutinrs_three::MeshBasicMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::MeshDepthMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::MeshDistanceMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::MeshLambertMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::MeshMatcapMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::MeshNormalMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::MeshPhongMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::MeshToonMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::PhysicalParameters` — [src/materials.rs](src/materials.rs#L62)  
`lutinrs_three::PointsMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::RawShaderMaterial` — [src/materials.rs](src/materials.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::ShaderMaterial` — [src/materials.rs](src/materials.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::ShaderParameters` — [src/materials.rs](src/materials.rs#L73) (data/selected CPU operations; backend not implied)  
`lutinrs_three::ShadowMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::SpriteMaterial` — [src/materials.rs](src/materials.rs)  
`lutinrs_three::StencilOperation` — [src/materials.rs](src/materials.rs#L18)  
`lutinrs_three::UniformValue` — [src/materials.rs](src/materials.rs#L71) (data/selected CPU operations; backend not implied)

## math

`lutinrs_three::Box2` — [src/math_extended.rs](src/math_extended.rs#L215)  
`lutinrs_three::Box3` — [src/math_extended.rs](src/math_extended.rs#L226)  
`lutinrs_three::ClipSpace` — [src/math_extended.rs](src/math_extended.rs#L121)  
`lutinrs_three::Color` — [src/math.rs](src/math.rs#L151)  
`lutinrs_three::ColorManagement` — [src/math_extended.rs](src/math_extended.rs#L361)  
`lutinrs_three::ColorSpace` — [src/math_extended.rs](src/math_extended.rs#L360)  
`lutinrs_three::Cylindrical` — [src/math_extended.rs](src/math_extended.rs#L334)  
`lutinrs_three::Euler` — [src/math.rs](src/math.rs#L92)  
`lutinrs_three::EulerOrder` — [src/math_extended.rs](src/math_extended.rs#L172)  
`lutinrs_three::Frustum` — [src/math_extended.rs](src/math_extended.rs#L311)  
`lutinrs_three::FrustumArray` — [src/math_extended.rs](src/math_extended.rs#L323)  
`lutinrs_three::Line3` — [src/math_extended.rs](src/math_extended.rs#L260)  
`lutinrs_three::MathError` — [src/math_extended.rs](src/math_extended.rs#L8)  
`lutinrs_three::MathUtils` — [src/math_extended.rs](src/math_extended.rs#L345)  
`lutinrs_three::Matrix2` — [src/math_extended.rs](src/math_extended.rs)  
`lutinrs_three::Matrix3` — [src/math_extended.rs](src/math_extended.rs)  
`lutinrs_three::Matrix4` — [src/math_extended.rs](src/math_extended.rs)  
`lutinrs_three::OrderedEuler` — [src/math_ops.rs](src/math_ops.rs#L257)  
`lutinrs_three::Plane` — [src/math_extended.rs](src/math_extended.rs#L269)  
`lutinrs_three::Quaternion` — [src/math.rs](src/math.rs#L110)  
`lutinrs_three::Ray` — [src/math_extended.rs](src/math_extended.rs#L289)  
`lutinrs_three::SeededRandom` — [src/lib.rs](src/lib.rs#L151)  
`lutinrs_three::Sphere` — [src/math_extended.rs](src/math_extended.rs#L249)  
`lutinrs_three::Spherical` — [src/math_extended.rs](src/math_extended.rs#L327)  
`lutinrs_three::SphericalHarmonics3` — [src/math_extended.rs](src/math_extended.rs#L338)  
`lutinrs_three::Triangle` — [src/math_extended.rs](src/math_extended.rs#L280)  
`lutinrs_three::Vector2` — [src/math.rs](src/math.rs#L4)  
`lutinrs_three::Vector3` — [src/math.rs](src/math.rs#L22)  
`lutinrs_three::Vector4` — [src/math_extended.rs](src/math_extended.rs#L15)

## model helpers

`lutinrs_three::ArrowHelper` — [src/helpers.rs](src/helpers.rs#L107)  
`lutinrs_three::AxesHelper` — [src/helpers.rs](src/helpers.rs#L19)  
`lutinrs_three::Box3Helper` — [src/helpers.rs](src/helpers.rs#L65)  
`lutinrs_three::BoxHelper` — [src/helpers.rs](src/helpers.rs#L70)  
`lutinrs_three::CameraHelper` — [src/helpers.rs](src/helpers.rs#L119)  
`lutinrs_three::DirectionalLightHelper` — [src/helpers.rs](src/helpers.rs#L135)  
`lutinrs_three::GridHelper` — [src/helpers.rs](src/helpers.rs#L32)  
`lutinrs_three::HemisphereLightHelper` — [src/helpers.rs](src/helpers.rs#L151)  
`lutinrs_three::PlaneHelper` — [src/helpers.rs](src/helpers.rs#L78)  
`lutinrs_three::PointLightHelper` — [src/helpers.rs](src/helpers.rs#L144)  
`lutinrs_three::PolarGridHelper` — [src/helpers.rs](src/helpers.rs#L50)  
`lutinrs_three::SphereHelper` — [src/helpers.rs](src/helpers.rs#L89)  
`lutinrs_three::SpotLightHelper` — [src/helpers.rs](src/helpers.rs#L160)

## modeling helpers

`lutinrs_three::DataUtils` — [src/utils.rs](src/utils.rs#L18)  
`lutinrs_three::ImageUtils` — [src/utils.rs](src/utils.rs#L147)  
`lutinrs_three::LoaderUtils` — [src/utils.rs](src/utils.rs#L250)  
`lutinrs_three::PixelChannels` — [src/utils.rs](src/utils.rs#L137)  
`lutinrs_three::ShapeUtils` — [src/utils.rs](src/utils.rs#L72)  
`lutinrs_three::TextureFit` — [src/utils.rs](src/utils.rs#L183)  
`lutinrs_three::TextureLayout` — [src/utils.rs](src/utils.rs#L195)  
`lutinrs_three::TextureUtils` — [src/utils.rs](src/utils.rs#L203)  
`lutinrs_three::UtilsError` — [src/utils.rs](src/utils.rs#L13)

## owned scene hierarchy

`lutinrs_three::AmbientOcclusion` — [src/scene.rs](src/scene.rs#L552)  
`lutinrs_three::ArenaError` — [src/arena.rs](src/arena.rs#L13)  
`lutinrs_three::ArenaWorldSnapshot` — [src/arena.rs](src/arena.rs#L30)  
`lutinrs_three::ArenaWorldTransform` — [src/arena.rs](src/arena.rs#L23)  
`lutinrs_three::Group` — [src/scene.rs](src/scene.rs#L388)  
`lutinrs_three::InstancedMesh` — [src/scene.rs](src/scene.rs#L263)  
`lutinrs_three::Mesh` — [src/scene.rs](src/scene.rs#L214)  
`lutinrs_three::MeshPhysicalMaterial` — [src/scene.rs](src/scene.rs#L144)  
`lutinrs_three::MeshStandardMaterial` — [src/scene.rs](src/scene.rs#L160)  
`lutinrs_three::Node` — [src/scene.rs](src/scene.rs#L417)  
`lutinrs_three::NodeId` — [src/arena.rs](src/arena.rs#L10)  
`lutinrs_three::Object3D` — [src/scene.rs](src/scene.rs#L6)  
`lutinrs_three::Scene` — [src/scene.rs](src/scene.rs#L519)  
`lutinrs_three::SceneArena` — [src/arena.rs](src/arena.rs#L44)

## planar geometry and extrusion

`lutinrs_three::ShapePoints` — [src/shape.rs](src/shape.rs#L268)  
`lutinrs_three::ExtrudeGeometry` — [src/shape.rs](src/shape.rs#L682)  
`lutinrs_three::ExtrudeOptions` — [src/shape.rs](src/shape.rs#L657)  
`lutinrs_three::Path` — [src/shape.rs](src/shape.rs#L27)  
`lutinrs_three::Shape` — [src/shape.rs](src/shape.rs#L262)

## procedural geometry

`lutinrs_three::BoxGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::CapsuleGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::CatmullRomCurve3` — [src/primitives.rs](src/primitives.rs#L1126)  
`lutinrs_three::CatmullRomType` — [src/primitives.rs](src/primitives.rs#L1133)  
`lutinrs_three::CircleGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::ConeGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::CylinderGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::DodecahedronGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::IcosahedronGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::LatheGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::OctahedronGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::PlaneGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::RingGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::RoundedBoxGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::SphereGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::TetrahedronGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::TorusGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::TorusKnotGeometry` — [src/primitives.rs](src/primitives.rs)  
`lutinrs_three::TubeGeometry` — [src/primitives.rs](src/primitives.rs)

## scene and raycasting

`lutinrs_three::Intersection` — [src/core.rs](src/core.rs#L160)  
`lutinrs_three::Layers` — [src/core.rs](src/core.rs#L6)  
`lutinrs_three::NodePath` — [src/core.rs](src/core.rs#L23)  
`lutinrs_three::RayCameraFrame` — [src/core.rs](src/core.rs#L174)  
`lutinrs_three::Raycaster` — [src/core.rs](src/core.rs#L176)  
`lutinrs_three::RaycastError` — [src/core.rs](src/core.rs#L166)

## scene fog

`lutinrs_three::Fog` — [src/fog.rs](src/fog.rs#L5)  
`lutinrs_three::FogExp2` — [src/fog.rs](src/fog.rs#L18)  
`lutinrs_three::FogMode` — [src/fog.rs](src/fog.rs#L30)

## scene objects

`lutinrs_three::TypedPoints` — [src/morph_objects.rs](src/morph_objects.rs#L98)  
`lutinrs_three::TypedLine` — [src/morph_objects.rs](src/morph_objects.rs#L54)  
`lutinrs_three::StaticMorphState` — [src/morph_objects.rs](src/morph_objects.rs#L9)  
`lutinrs_three::LineTopology` — [src/morph_objects.rs](src/morph_objects.rs#L7)  
`lutinrs_three::TypedInstancedMesh` — [src/objects.rs](src/objects.rs#L671)  
`lutinrs_three::AdditionalObject` — [src/objects.rs](src/objects.rs#L487)  
`lutinrs_three::BatchedMesh` — [src/objects.rs](src/objects.rs#L215)  
`lutinrs_three::BatchDraw` — [src/objects.rs](src/objects.rs#L207)  
`lutinrs_three::BatchDrawList` — [src/objects.rs](src/objects.rs#L213)  
`lutinrs_three::BatchDrawOrder` — [src/objects.rs](src/objects.rs#L205)  
`lutinrs_three::BatchDrawRun` — [src/objects.rs](src/objects.rs#L211)  
`lutinrs_three::BatchInstance` — [src/objects.rs](src/objects.rs#L201)  
`lutinrs_three::ClippingGroup` — [src/objects.rs](src/objects.rs#L475)  
`lutinrs_three::Line` — [src/objects.rs](src/objects.rs)  
`lutinrs_three::LineLoop` — [src/objects.rs](src/objects.rs)  
`lutinrs_three::LineObject` — [src/objects.rs](src/objects.rs#L14)  
`lutinrs_three::LineSegments` — [src/objects.rs](src/objects.rs)  
`lutinrs_three::Lod` — [src/objects.rs](src/objects.rs#L135)  
`lutinrs_three::LOD` — [src/objects.rs](src/objects.rs#L137)  
`lutinrs_three::LodLevel` — [src/objects.rs](src/objects.rs#L133)  
`lutinrs_three::MeshPrimitive` — [src/objects.rs](src/objects.rs#L497)  
`lutinrs_three::MultiMesh` — [src/objects.rs](src/objects.rs#L500)  
`lutinrs_three::ObjectError` — [src/objects.rs](src/objects.rs#L7)  
`lutinrs_three::Points` — [src/objects.rs](src/objects.rs#L89)  
`lutinrs_three::PointsGeometry` — [src/objects.rs](src/objects.rs#L76)  
`lutinrs_three::Sprite` — [src/objects.rs](src/objects.rs#L108)  
`lutinrs_three::TypedMesh` — [src/objects.rs](src/objects.rs#L574)

## static glTF export

`lutinrs_three::export_gltf_json_with_gpu_instances` — [src/glb.rs](src/glb.rs#L1129)  
`lutinrs_three::export_typed_instanced_glb` — [src/glb.rs](src/glb.rs#L957)  
`lutinrs_three::export_typed_instanced_gltf_json` — [src/glb.rs](src/glb.rs#L1149)  
`lutinrs_three::export_glb_with_gpu_instances` — [src/glb.rs](src/glb.rs#L945)  
`lutinrs_three::export_glb` — [src/glb.rs](src/glb.rs#L942)  
`lutinrs_three::export_gltf_json` — [src/glb.rs](src/glb.rs#L1128)  
`lutinrs_three::ExportError` — [src/glb.rs](src/glb.rs#L12)  
`lutinrs_three::GltfDocument` — [src/glb.rs](src/glb.rs#L1127)

## static glTF import

`lutinrs_three::GltfImageInput` — [src/import.rs](src/import.rs#L402)  
`lutinrs_three::import_glb` — [src/import.rs](src/import.rs#L1536)  
`lutinrs_three::import_glb_with_images` — [src/import.rs](src/import.rs#L1539)  
`lutinrs_three::import_gltf_json` — [src/import.rs](src/import.rs#L1620)  
`lutinrs_three::import_gltf_json_with_resources` — [src/import.rs](src/import.rs#L1626)  
`lutinrs_three::ImportError` — [src/import.rs](src/import.rs#L10)  
`lutinrs_three::import_typed_instanced_glb` — [src/import.rs](src/import.rs#L1497)  
`lutinrs_three::import_typed_instanced_gltf_json` — [src/import.rs](src/import.rs#L1507)

`lutinrs_three::GltfImportOptions` — [src/import.rs](src/import.rs#L1365)  
`lutinrs_three::GltfAssetInfo` — [src/import.rs](src/import.rs#L1372)  
`lutinrs_three::GltfSceneInfo` — [src/import.rs](src/import.rs#L1377)  
`lutinrs_three::GltfSceneCatalog` — [src/import.rs](src/import.rs#L1383)  
`lutinrs_three::glb_scene_catalog` — [src/import.rs](src/import.rs#L1450)  
`lutinrs_three::gltf_json_scene_catalog` — [src/import.rs](src/import.rs#L1453)  
`lutinrs_three::import_glb_with_options` — [src/import.rs](src/import.rs#L1558)  
`lutinrs_three::import_gltf_json_with_options` — [src/import.rs](src/import.rs#L1636)  

## texture data/sampling

`lutinrs_three::TexturePatch` — [src/textures.rs](src/textures.rs#L107)  
`lutinrs_three::CanvasTexture` — [src/textures.rs](src/textures.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::CompressedArrayTexture` — [src/textures.rs](src/textures.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::CompressedCubeTexture` — [src/textures.rs](src/textures.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::CompressedMip` — [src/textures.rs](src/textures.rs#L57) (data/selected CPU operations; backend not implied)  
`lutinrs_three::CompressedTexture` — [src/textures.rs](src/textures.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::CubeDepthTexture` — [src/textures.rs](src/textures.rs)  
`lutinrs_three::CubeTexture` — [src/textures.rs](src/textures.rs)  
`lutinrs_three::Data3DTexture` — [src/textures.rs](src/textures.rs)  
`lutinrs_three::DataArrayTexture` — [src/textures.rs](src/textures.rs)  
`lutinrs_three::DataTexture` — [src/textures.rs](src/textures.rs)  
`lutinrs_three::DepthTexture` — [src/textures.rs](src/textures.rs)  
`lutinrs_three::ExternalTexture` — [src/textures.rs](src/textures.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::ExternalTextureKind` — [src/textures.rs](src/textures.rs#L59) (data/selected CPU operations; backend not implied)  
`lutinrs_three::FramebufferTexture` — [src/textures.rs](src/textures.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::HTMLTexture` — [src/textures.rs](src/textures.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::PixelFormat` — [src/textures.rs](src/textures.rs#L22)  
`lutinrs_three::Source` — [src/textures.rs](src/textures.rs#L68)  
`lutinrs_three::SourceData` — [src/textures.rs](src/textures.rs#L61)  
`lutinrs_three::TexelData` — [src/textures.rs](src/textures.rs#L25)  
`lutinrs_three::Texture` — [src/textures.rs](src/textures.rs#L91)  
`lutinrs_three::TextureError` — [src/textures.rs](src/textures.rs#L8)  
`lutinrs_three::TextureFilter` — [src/textures.rs](src/textures.rs#L14)  
`lutinrs_three::TextureImage` — [src/textures.rs](src/textures.rs#L32)  
`lutinrs_three::TextureMapping` — [src/textures.rs](src/textures.rs#L20)  
`lutinrs_three::TextureMipChain` — [src/textures.rs](src/textures.rs#L516)  
`lutinrs_three::TextureMipKind` — [src/textures.rs](src/textures.rs#L514)  
`lutinrs_three::TextureSource` — [src/textures.rs](src/textures.rs#L362)  
`lutinrs_three::VideoFrameTexture` — [src/textures.rs](src/textures.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::VideoTexture` — [src/textures.rs](src/textures.rs) (data/selected CPU operations; backend not implied)  
`lutinrs_three::Wrapping` — [src/textures.rs](src/textures.rs#L12)

## triangle geometry

`lutinrs_three::Bounds` — [src/geometry.rs](src/geometry.rs#L24)  
`lutinrs_three::BufferGeometry` — [src/geometry.rs](src/geometry.rs#L41)  
`lutinrs_three::GeometryError` — [src/geometry.rs](src/geometry.rs#L5)  
`lutinrs_three::GeometryReport` — [src/geometry.rs](src/geometry.rs#L196)

## triangle spatial index

`lutinrs_three::SpatialHit` — [src/spatial.rs](src/spatial.rs#L10)  
`lutinrs_three::TriangleBvh` — [src/spatial.rs](src/spatial.rs#L8)

## typed geometry data

`lutinrs_three::InterleavedJsonRecord` — [src/buffer_json.rs](src/buffer_json.rs#L62)  
`lutinrs_three::WireframeIndexData` — [src/attributes.rs](src/attributes.rs#L258)  
`lutinrs_three::BufferJsonScalar` — [src/buffer_json.rs](src/buffer_json.rs#L15)  
`lutinrs_three::AttributeData` — [src/attributes.rs](src/attributes.rs#L129)  
`lutinrs_three::AttributeError` — [src/attributes.rs](src/attributes.rs#L11)  
`lutinrs_three::AttributeScalar` — [src/attributes.rs](src/attributes.rs#L19)  
`lutinrs_three::BufferAttribute` — [src/attributes.rs](src/attributes.rs#L91)  
`lutinrs_three::BufferGeometryData` — [src/attributes.rs](src/attributes.rs#L266)  
`lutinrs_three::BufferUsage` — [src/attributes.rs](src/attributes.rs#L55)  
`lutinrs_three::DrawRange` — [src/attributes.rs](src/attributes.rs#L253)  
`lutinrs_three::Float16` — [src/attributes.rs](src/attributes.rs#L144)  
`lutinrs_three::Float16BufferAttribute` — [src/attributes.rs](src/attributes.rs#L175)  
`lutinrs_three::Float32BufferAttribute` — [src/attributes.rs](src/attributes.rs#L174)  
`lutinrs_three::GeometryAttributes` — [src/attributes.rs](src/attributes.rs#L249)  
`lutinrs_three::GeometryGroup` — [src/attributes.rs](src/attributes.rs#L251)  
`lutinrs_three::InstancedBufferAttribute` — [src/attributes.rs](src/attributes.rs#L227)  
`lutinrs_three::InstancedBufferGeometry` — [src/attributes.rs](src/attributes.rs#L391)  
`lutinrs_three::InstancedInterleavedBuffer` — [src/attributes.rs](src/attributes.rs#L238)  
`lutinrs_three::Int16BufferAttribute` — [src/attributes.rs](src/attributes.rs#L179)  
`lutinrs_three::Int32BufferAttribute` — [src/attributes.rs](src/attributes.rs#L177)  
`lutinrs_three::Int8BufferAttribute` — [src/attributes.rs](src/attributes.rs#L181)  
`lutinrs_three::InterleavedBuffer` — [src/attributes.rs](src/attributes.rs#L185)  
`lutinrs_three::InterleavedBufferAttribute` — [src/attributes.rs](src/attributes.rs#L200)  
`lutinrs_three::Uint16BufferAttribute` — [src/attributes.rs](src/attributes.rs#L178)  
`lutinrs_three::Uint32BufferAttribute` — [src/attributes.rs](src/attributes.rs#L176)  
`lutinrs_three::Uint8BufferAttribute` — [src/attributes.rs](src/attributes.rs#L180)  
`lutinrs_three::Uint8Clamped` — [src/attributes.rs](src/attributes.rs#L165)  
`lutinrs_three::Uint8ClampedBufferAttribute` — [src/attributes.rs](src/attributes.rs#L182)  
`lutinrs_three::UpdateRange` — [src/attributes.rs](src/attributes.rs#L57)

For individual upstream methods, see [THREE_R188_CORE_METHODS.md](THREE_R188_CORE_METHODS.md) and [THREE_R188_MATH_METHODS.md](THREE_R188_MATH_METHODS.md); [THREE_R188_EXPORTS.md](THREE_R188_EXPORTS.md), the TSL and addon inventories explicitly track missing families. No integration into the repository's global `cargo api` index is included here.

## native Three JSON assets

`lutinrs_three::export_three_json` — [src/three_json.rs](src/three_json.rs#L299)  
`lutinrs_three::ThreeJsonError` — [src/three_json.rs](src/three_json.rs#L10)

## local image codecs

`lutinrs_three::HDRLoader` — [src/hdr.rs](src/hdr.rs#L10)  
`lutinrs_three::RGBELoader` — [src/hdr.rs](src/hdr.rs#L11)  
`lutinrs_three::TGALoader` — [src/tga.rs](src/tga.rs#L131)  
`lutinrs_three::TgaError` — [src/tga.rs](src/tga.rs#L18)

## local compressed texture codecs

`lutinrs_three::KtxLevel` — [src/ktx.rs](src/ktx.rs#L98)  
`lutinrs_three::KtxKind` — [src/ktx.rs](src/ktx.rs#L20)  
`lutinrs_three::KtxFormat` — [src/ktx.rs](src/ktx.rs#L26)  
`lutinrs_three::KtxError` — [src/ktx.rs](src/ktx.rs#L15)  
`lutinrs_three::KtxData` — [src/ktx.rs](src/ktx.rs#L102)  
`lutinrs_three::KTXLoader` — [src/ktx.rs](src/ktx.rs#L176)  
`lutinrs_three::DDSLoader` — [src/dds.rs](src/dds.rs#L182)  
`lutinrs_three::DdsError` — [src/dds.rs](src/dds.rs#L28)  
`lutinrs_three::DdsFormat` — [src/dds.rs](src/dds.rs#L43)  
`lutinrs_three::DdsKind` — [src/dds.rs](src/dds.rs#L71)  
`lutinrs_three::DdsAlphaMode` — [src/dds.rs](src/dds.rs#L80)  
`lutinrs_three::DdsData` — [src/dds.rs](src/dds.rs#L88)  
`lutinrs_three::DdsTexture` — [src/dds.rs](src/dds.rs#L163)

## local SVG modeling

`lutinrs_three::SVGLoader` — [src/svg.rs](src/svg.rs#L36)  
`lutinrs_three::SvgError` — [src/svg.rs](src/svg.rs#L10)  
`lutinrs_three::SvgDocument` — [src/svg.rs](src/svg.rs#L34)  
`lutinrs_three::SvgPath` — [src/svg.rs](src/svg.rs#L32)  
`lutinrs_three::SvgFillRule` — [src/svg.rs](src/svg.rs#L16)  
`lutinrs_three::SvgFilledShape` — [src/svg.rs](src/svg.rs#L331)

## nonconvex planar mesh cut

`lutinrs_three::split_closed_mesh` — [src/mesh_cut.rs](src/mesh_cut.rs#L263)  
`lutinrs_three::MeshCutError` — [src/mesh_cut.rs](src/mesh_cut.rs#L34)  
`lutinrs_three::MeshCutPlane` — [src/mesh_cut.rs](src/mesh_cut.rs#L41)  
`lutinrs_three::MeshCutOptions` — [src/mesh_cut.rs](src/mesh_cut.rs#L53)  
`lutinrs_three::MeshCutPart` — [src/mesh_cut.rs](src/mesh_cut.rs#L59)  
`lutinrs_three::MeshCutResult` — [src/mesh_cut.rs](src/mesh_cut.rs#L66)

- `lutinrs_three::KTX2Loader` — [src/ktx.rs](src/ktx.rs#L328)
- `lutinrs_three::Ktx2Data` — [src/ktx.rs](src/ktx.rs#L319)

- `lutinrs_three::LUTCubeLoader` — [src/lut.rs](src/lut.rs#L97)
- `lutinrs_three::LUT3dlLoader` — [src/lut.rs](src/lut.rs#L139)
- `lutinrs_three::Lut3D` — [src/lut.rs](src/lut.rs#L12)
- `lutinrs_three::LutStorage` — [src/lut.rs](src/lut.rs#L10)

- `lutinrs_three::PCDLoader` — [src/pcd.rs](src/pcd.rs#L134)
- `lutinrs_three::PcdData` — [src/pcd.rs](src/pcd.rs#L118)
- `lutinrs_three::PcdError` — [src/pcd.rs](src/pcd.rs#L12)
- `lutinrs_three::PcdEncoding` — [src/pcd.rs](src/pcd.rs#L17)

- `lutinrs_three::MTLLoader` — [src/mtl.rs](src/mtl.rs#L95)
- `lutinrs_three::MtlDocument` — [src/mtl.rs](src/mtl.rs#L58)
- `lutinrs_three::MtlMaterial` — [src/mtl.rs](src/mtl.rs#L19)
- `lutinrs_three::MtlMap` — [src/mtl.rs](src/mtl.rs#L17)
- `lutinrs_three::MtlMapKind` — [src/mtl.rs](src/mtl.rs#L14)
- `lutinrs_three::MtlOptions` — [src/mtl.rs](src/mtl.rs#L93)
- `lutinrs_three::MtlError` — [src/mtl.rs](src/mtl.rs#L9)

- `lutinrs_three::GeometryMergeGroups` — [src/geometry_utils.rs](src/geometry_utils.rs#L10)
- `lutinrs_three::TriangleDrawMode` — [src/geometry_utils.rs](src/geometry_utils.rs#L163)
- `lutinrs_three::merge_attributes` — [src/geometry_utils.rs](src/geometry_utils.rs#L21)
- `lutinrs_three::merge_geometries` — [src/geometry_utils.rs](src/geometry_utils.rs#L42)
- `lutinrs_three::merge_geometry_data` — [src/geometry_utils.rs](src/geometry_utils.rs#L47)
- `lutinrs_three::deep_clone_attribute` — [src/geometry_utils.rs](src/geometry_utils.rs#L94)
- `lutinrs_three::remap_attribute` — [src/geometry_utils.rs](src/geometry_utils.rs#L95)
- `lutinrs_three::estimate_bytes_used` — [src/geometry_utils.rs](src/geometry_utils.rs#L106)
- `lutinrs_three::merge_vertices` — [src/geometry_utils.rs](src/geometry_utils.rs#L114)
- `lutinrs_three::merge_groups` — [src/geometry_utils.rs](src/geometry_utils.rs#L145)
- `lutinrs_three::to_triangles_draw_mode` — [src/geometry_utils.rs](src/geometry_utils.rs#L166)

- `lutinrs_three::InterleavedAttributes` — [src/geometry_utils.rs](src/geometry_utils.rs#L184)
- `lutinrs_three::interleave_attributes` — [src/geometry_utils.rs](src/geometry_utils.rs#L220)
- `lutinrs_three::deinterleave_attribute` — [src/geometry_utils.rs](src/geometry_utils.rs#L237)
- `lutinrs_three::deinterleave_geometry` — [src/geometry_utils.rs](src/geometry_utils.rs#L240)
- `lutinrs_three::compute_morphed_attributes` — [src/geometry_utils.rs](src/geometry_utils.rs#L244)
- `lutinrs_three::to_creased_normals` — [src/geometry_utils.rs](src/geometry_utils.rs#L257)

- `lutinrs_three::TangentSpaceGenerator` — [src/geometry_utils.rs](src/geometry_utils.rs#L301)
- `lutinrs_three::AngleWeightedTangentSpace` — [src/geometry_utils.rs](src/geometry_utils.rs#L305)
- `lutinrs_three::compute_tangent_space_with` — [src/geometry_utils.rs](src/geometry_utils.rs#L357)
- `lutinrs_three::compute_corner_tangents` — [src/geometry_utils.rs](src/geometry_utils.rs#L393)
- `lutinrs_three::compute_mikk_tspace_tangents` — [src/geometry_utils.rs](src/geometry_utils.rs#L397)

- `lutinrs_three::MeshSurfaceSampler` — [src/surface_sampler.rs](src/surface_sampler.rs#L16)
- `lutinrs_three::SurfaceSample` — [src/surface_sampler.rs](src/surface_sampler.rs#L8)

- `lutinrs_three::ConvexHull` — [src/hull.rs](src/hull.rs#L40)
- `lutinrs_three::ConvexGeometry` — [src/hull.rs](src/hull.rs#L204)
- `lutinrs_three::HullFace` — [src/hull.rs](src/hull.rs#L20)

- `lutinrs_three::ParametricGeometry` — [src/parametric.rs](src/parametric.rs#L24)
- `lutinrs_three::ParametricOptions` — [src/parametric.rs](src/parametric.rs#L11)
- `lutinrs_three::ParametricFunctions` — [src/parametric.rs](src/parametric.rs#L74)
- `lutinrs_three::ParametricPoint` — [src/parametric.rs](src/parametric.rs#L6)

- `lutinrs_three::DecalGeometry` — [src/decal.rs](src/decal.rs#L64)
- `lutinrs_three::DecalError` — [src/decal.rs](src/decal.rs#L10)

- `lutinrs_three::decode_jpeg_texture` — [src/jpeg_decode.rs](src/jpeg_decode.rs#L374)

- `lutinrs_three::JpegEncodeOptions` — [src/jpeg_encode.rs](src/jpeg_encode.rs#L25)
- `lutinrs_three::JpegSubsampling` — [src/jpeg_encode.rs](src/jpeg_encode.rs#L23)
- `lutinrs_three::encode_jpeg_gray8` — [src/jpeg_encode.rs](src/jpeg_encode.rs#L190)
- `lutinrs_three::encode_jpeg_rgb8` — [src/jpeg_encode.rs](src/jpeg_encode.rs#L187)
- `lutinrs_three::encode_jpeg_rgba8` — [src/jpeg_encode.rs](src/jpeg_encode.rs#L188)

- `lutinrs_three::GltfContainerOptions` — [src/glb.rs](src/glb.rs#L79)
- `lutinrs_three::GltfTextureEncoding` — [src/glb.rs](src/glb.rs#L77)
- `lutinrs_three::export_glb_with_options` — [src/glb.rs](src/glb.rs#L946)
- `lutinrs_three::export_gltf_json_with_options` — [src/glb.rs](src/glb.rs#L1130)

- `lutinrs_three::Ktx2Supercompression` — [src/ktx.rs](src/ktx.rs#L321)

- `lutinrs_three::EXRLoader` — [src/exr.rs](src/exr.rs#L381)
- `lutinrs_three::ExrError` — [src/exr.rs](src/exr.rs#L15)
- `lutinrs_three::ExrCompression` — [src/exr.rs](src/exr.rs#L20)
- `lutinrs_three::ExrLineOrder` — [src/exr.rs](src/exr.rs#L25)
- `lutinrs_three::ExrWindow` — [src/exr.rs](src/exr.rs#L29)
- `lutinrs_three::ExrAttribute` — [src/exr.rs](src/exr.rs#L38)
- `lutinrs_three::ExrChannelData` — [src/exr.rs](src/exr.rs#L40)
- `lutinrs_three::ExrChannel` — [src/exr.rs](src/exr.rs#L62)
- `lutinrs_three::ExrImage` — [src/exr.rs](src/exr.rs#L64)
- `lutinrs_three::decode_exr_texture` — [src/exr.rs](src/exr.rs#L487)

- `lutinrs_three::EXRExporter` — [src/exr_export.rs](src/exr_export.rs#L69)
- `lutinrs_three::ExrExportOptions` — [src/exr_export.rs](src/exr_export.rs#L13)
- `lutinrs_three::ExrOutputType` — [src/exr_export.rs](src/exr_export.rs#L11)
- `lutinrs_three::encode_exr_texture` — [src/exr_export.rs](src/exr_export.rs#L162)

- `lutinrs_three::ExrStorage` — [src/exr.rs](src/exr.rs#L27)

- `lutinrs_three::encode_png_rgba8_compressed` — [src/png_decode.rs](src/png_decode.rs#L26)

- `lutinrs_three::OBB` — [src/spatial_shapes.rs](src/spatial_shapes.rs#L23)
- `lutinrs_three::Capsule` — [src/spatial_shapes.rs](src/spatial_shapes.rs#L119)

- `lutinrs_three::ImprovedNoise` — [src/noise.rs](src/noise.rs#L34)
- `lutinrs_three::SimplexNoise` — [src/noise.rs](src/noise.rs#L53)
- `lutinrs_three::ColorConverter` — [src/color_addons.rs](src/color_addons.rs#L4)
- `lutinrs_three::ColorMapStop` — [src/color_addons.rs](src/color_addons.rs#L22)
- `lutinrs_three::ColorMapKeyword` — [src/color_addons.rs](src/color_addons.rs#L28)
- `lutinrs_three::Lut` — [src/color_addons.rs](src/color_addons.rs#L36)

- `lutinrs_three::MikkTriangleTangentSpace` — [src/mikk_triangles.rs](src/mikk_triangles.rs#L23)
- `lutinrs_three::compute_tangent_space_for_uv` — [src/geometry_utils.rs](src/geometry_utils.rs#L361)
- `lutinrs_three::compute_mikk_triangle_tangents` — [src/geometry_utils.rs](src/geometry_utils.rs#L403)

- `lutinrs_three::compute_material_mikk_triangle_tangents` — [src/geometry_utils.rs](src/geometry_utils.rs#L417)

- `lutinrs_three::TessellateModifier` — [src/modifiers.rs](src/modifiers.rs#L6)
- `lutinrs_three::TessellationResult` — [src/modifiers.rs](src/modifiers.rs#L9)

- `lutinrs_three::EdgeSplitModifier` — [src/modifiers.rs](src/modifiers.rs#L122)

- `lutinrs_three::SimplifyModifier` — [src/simplify.rs](src/simplify.rs#L35)
- `lutinrs_three::SimplificationResult` — [src/simplify.rs](src/simplify.rs#L46)

- `lutinrs_three::SpatialClosestPoint` — [src/spatial.rs](src/spatial.rs#L114)

- `lutinrs_three::Octree` — [src/spatial.rs](src/spatial.rs#L270)
- `lutinrs_three::OctreeOptions` — [src/spatial.rs](src/spatial.rs#L265)

- `lutinrs_three::TIFFLoader` — [src/tiff.rs](src/tiff.rs#L154)
- `lutinrs_three::TiffImage` — [src/tiff.rs](src/tiff.rs#L48)
- `lutinrs_three::TiffMetadata` — [src/tiff.rs](src/tiff.rs#L41)
- `lutinrs_three::TiffByteOrder` — [src/tiff.rs](src/tiff.rs#L15)
- `lutinrs_three::TiffCompression` — [src/tiff.rs](src/tiff.rs#L33)
- `lutinrs_three::TiffPhotometric` — [src/tiff.rs](src/tiff.rs#L35)
- `lutinrs_three::TiffError` — [src/tiff.rs](src/tiff.rs#L10)

- `lutinrs_three::TiffStorage` — [src/tiff.rs](src/tiff.rs#L39)

- `lutinrs_three::TiffContainer` — [src/tiff.rs](src/tiff.rs#L31)

- `lutinrs_three::TiffSampleFormat` — [src/tiff.rs](src/tiff.rs#L37)

- `lutinrs_three::PlyReadOptions` — [src/ply.rs](src/ply.rs#L335)
- `lutinrs_three::PlyPrimitive` — [src/ply.rs](src/ply.rs#L344)
- `lutinrs_three::PlyTypedData` — [src/ply.rs](src/ply.rs#L346)

- `lutinrs_three::PlyColorEncoding` — [src/ply.rs](src/ply.rs#L515)
- `lutinrs_three::PlyTypedExportOptions` — [src/ply.rs](src/ply.rs#L517)

- `lutinrs_three::PlySceneAttributePolicy` — [src/ply.rs](src/ply.rs#L633)
- `lutinrs_three::PlySceneOptions` — [src/ply.rs](src/ply.rs#L635)

- `lutinrs_three::StlNormalPolicy` — [src/stl_color.rs](src/stl_color.rs#L6)
- `lutinrs_three::StlColorMode` — [src/stl_color.rs](src/stl_color.rs#L8)
- `lutinrs_three::StlFormat` — [src/stl_color.rs](src/stl_color.rs#L10)
- `lutinrs_three::StlReadOptions` — [src/stl_color.rs](src/stl_color.rs#L12)
- `lutinrs_three::StlTypedData` — [src/stl_color.rs](src/stl_color.rs#L15)

- `lutinrs_three::StlMagicsOptions` — [src/stl_color.rs](src/stl_color.rs#L102)

- `lutinrs_three::ObjAuxPrimitive` — [src/mesh_text_import.rs](src/mesh_text_import.rs#L531)
- `lutinrs_three::ObjAuxPart` — [src/mesh_text_import.rs](src/mesh_text_import.rs#L533)
- `lutinrs_three::ObjMixedDocument` — [src/mesh_text_import.rs](src/mesh_text_import.rs#L540)
- `lutinrs_three::ObjRecordRef` — [src/mesh_text_import.rs](src/mesh_text_import.rs#L538)

- `lutinrs_three::ToneMapping` — [src/tone_mapping.rs](src/tone_mapping.rs#L7)
- `lutinrs_three::ToneMappingSettings` — [src/tone_mapping.rs](src/tone_mapping.rs#L21)
- `lutinrs_three::StudioDisplaySettings` — [src/studio.rs](src/studio.rs#L117)
- `lutinrs_three::render_studio_with_display` — [src/studio.rs](src/studio.rs#L2094)
- `lutinrs_three::render_camera_with_display` — [src/studio.rs](src/studio.rs#L2810)
- `lutinrs_three::render_four_views_with_display` — [src/studio.rs](src/studio.rs#L2632)
- `lutinrs_three::EnvironmentShOptions` — [src/environment_sh.rs](src/environment_sh.rs#L9)
- `lutinrs_three::EnvironmentShError` — [src/environment_sh.rs](src/environment_sh.rs#L17)
- `lutinrs_three::EnvironmentShProjection` — [src/environment_sh.rs](src/environment_sh.rs#L23)
- `lutinrs_three::project_environment_sh` — [src/environment_sh.rs](src/environment_sh.rs#L86)

- `lutinrs_three::NURBSCurve` — [src/nurbs.rs](src/nurbs.rs#L123)
- `lutinrs_three::NURBSSurface` — [src/nurbs.rs](src/nurbs.rs#L189)
- `lutinrs_three::NURBSVolume` — [src/nurbs.rs](src/nurbs.rs#L224)
- `lutinrs_three::NURBSUtils` — [src/nurbs.rs](src/nurbs.rs#L244)
- `lutinrs_three::NurbsAxis` — [src/nurbs.rs](src/nurbs.rs#L39)
- `lutinrs_three::NurbsBasis` — [src/nurbs.rs](src/nurbs.rs#L41)
- `lutinrs_three::NurbsControlPoint` — [src/nurbs.rs](src/nurbs.rs#L27)
- `lutinrs_three::NurbsEvaluation` — [src/nurbs.rs](src/nurbs.rs#L162)
- `lutinrs_three::NurbsError` — [src/nurbs.rs](src/nurbs.rs#L14)

- `lutinrs_three::NurbsPoint` — [src/nurbs.rs](src/nurbs.rs#L9)

- `lutinrs_three::NurbsHomogeneousPoint` — [src/nurbs.rs](src/nurbs.rs#L10)

- `lutinrs_three::GrannyKnot` — [src/curve_extras.rs](src/curve_extras.rs#L105)
- `lutinrs_three::KnotCurve` — [src/curve_extras.rs](src/curve_extras.rs#L106)
- `lutinrs_three::HelixCurve` — [src/curve_extras.rs](src/curve_extras.rs#L107)
- `lutinrs_three::HeartCurve` — [src/curve_extras.rs](src/curve_extras.rs#L108)
- `lutinrs_three::VivianiCurve` — [src/curve_extras.rs](src/curve_extras.rs#L109)
- `lutinrs_three::TrefoilKnot` — [src/curve_extras.rs](src/curve_extras.rs#L110)
- `lutinrs_three::TorusKnot` — [src/curve_extras.rs](src/curve_extras.rs#L111)
- `lutinrs_three::CinquefoilKnot` — [src/curve_extras.rs](src/curve_extras.rs#L112)
- `lutinrs_three::TrefoilPolynomialKnot` — [src/curve_extras.rs](src/curve_extras.rs#L113)
- `lutinrs_three::FigureEightPolynomialKnot` — [src/curve_extras.rs](src/curve_extras.rs#L114)
- `lutinrs_three::DecoratedTorusKnot4a` — [src/curve_extras.rs](src/curve_extras.rs#L115)
- `lutinrs_three::DecoratedTorusKnot4b` — [src/curve_extras.rs](src/curve_extras.rs#L116)
- `lutinrs_three::DecoratedTorusKnot5a` — [src/curve_extras.rs](src/curve_extras.rs#L117)
- `lutinrs_three::DecoratedTorusKnot5c` — [src/curve_extras.rs](src/curve_extras.rs#L118)

- `lutinrs_three::VertexNormalsHelper` — [src/helpers.rs](src/helpers.rs#L234)
- `lutinrs_three::VertexTangentsHelper` — [src/helpers.rs](src/helpers.rs#L253)

- `lutinrs_three::ShapeFillRule` — [src/shape.rs](src/shape.rs#L1077)
- `lutinrs_three::Font` — [src/font.rs](src/font.rs#L30)
- `lutinrs_three::FontLoader` — [src/font.rs](src/font.rs#L39)
- `lutinrs_three::FontError` — [src/font.rs](src/font.rs#L9)
- `lutinrs_three::FontDirection` — [src/font.rs](src/font.rs#L19)
- `lutinrs_three::TypefaceGlyph` — [src/font.rs](src/font.rs#L24)
- `lutinrs_three::TextGeometry` — [src/font.rs](src/font.rs#L169)
- `lutinrs_three::TextGeometryOptions` — [src/font.rs](src/font.rs#L162)

- `lutinrs_three::TTFLoader` — [src/font/ttf.rs](src/font/ttf.rs#L386)

- `lutinrs_three::glb_material_variant_names` — [src/import.rs](src/import.rs#L1488)
- `lutinrs_three::gltf_json_material_variant_names` — [src/import.rs](src/import.rs#L1491)
- `lutinrs_three::import_glb_with_material_variant` — [src/import.rs](src/import.rs#L1543)
- `lutinrs_three::import_glb_with_material_variant_and_images` — [src/import.rs](src/import.rs#L1546)
- `lutinrs_three::import_gltf_json_with_material_variant` — [src/import.rs](src/import.rs#L1629)

- `lutinrs_three::import_glb_with_r188_material_extensions` — [src/import.rs](src/import.rs#L1551)
- `lutinrs_three::import_gltf_json_with_r188_material_extensions` — [src/import.rs](src/import.rs#L1632)
- `lutinrs_three::export_glb_with_r188_material_extensions` — [src/glb.rs](src/glb.rs#L951)
- `lutinrs_three::export_gltf_json_with_r188_material_extensions` — [src/glb.rs](src/glb.rs#L1146)

- `lutinrs_three::MeshoptMode` — [src/meshopt_decode.rs](src/meshopt_decode.rs#L8)
- `lutinrs_three::MeshoptFilter` — [src/meshopt_decode.rs](src/meshopt_decode.rs#L10)
- `lutinrs_three::MeshoptError` — [src/meshopt_decode.rs](src/meshopt_decode.rs#L12)
- `lutinrs_three::decode_meshopt` — [src/meshopt_decode.rs](src/meshopt_decode.rs#L224)

- `lutinrs_three::MeshoptKhrFilter` — [src/meshopt_decode.rs](src/meshopt_decode.rs#L267)
- `lutinrs_three::decode_meshopt_khr` — [src/meshopt_decode.rs](src/meshopt_decode.rs#L386)

- `lutinrs_three::MeshBooleanOperation` — [src/mesh_boolean.rs](src/mesh_boolean.rs#L21)
- `lutinrs_three::MeshBooleanOptions` — [src/mesh_boolean.rs](src/mesh_boolean.rs#L23)
- `lutinrs_three::MeshBooleanStats` — [src/mesh_boolean.rs](src/mesh_boolean.rs#L39)
- `lutinrs_three::MeshBooleanResult` — [src/mesh_boolean.rs](src/mesh_boolean.rs#L54)
- `lutinrs_three::MeshBooleanError` — [src/mesh_boolean.rs](src/mesh_boolean.rs#L61)
- `lutinrs_three::boolean_closed_mesh` — [src/mesh_boolean.rs](src/mesh_boolean.rs#L471)

- `lutinrs_three::MeshBooleanOperand` — [src/mesh_boolean.rs](src/mesh_boolean.rs#L45)
- `lutinrs_three::MeshBooleanCorner` — [src/mesh_boolean.rs](src/mesh_boolean.rs#L49)
- `lutinrs_three::TypedMeshBooleanResult` — [src/mesh_boolean_typed.rs](src/mesh_boolean_typed.rs#L12)
- `lutinrs_three::boolean_closed_typed_mesh` — [src/mesh_boolean_typed.rs](src/mesh_boolean_typed.rs#L144)

- `lutinrs_three::StudioWorkLimits` — [src/studio.rs](src/studio.rs#L43)
- `lutinrs_three::StudioBudgetKind` — [src/studio.rs](src/studio.rs#L38)
- `lutinrs_three::StudioWorkReport` — [src/studio.rs](src/studio.rs#L64)
- `lutinrs_three::StudioRenderResult` — [src/studio.rs](src/studio.rs#L73)
- `lutinrs_three::render_studio_with_work_limits` — [src/studio.rs](src/studio.rs#L2099)
- `lutinrs_three::render_camera_with_work_limits` — [src/studio.rs](src/studio.rs#L2813)
- `lutinrs_three::render_four_views_with_work_limits` — [src/studio.rs](src/studio.rs#L2635)

### Ordinary static asset method additions

- `GLTFLoader::parse_glb_with_options`, `parse_json_with_options`, `glb_scene_catalog`, `json_scene_catalog` ([import.rs](src/import.rs)); zero-initialized unbacked accessors supported.
- `ObjMixedDocument::into_named_group` ([mesh_text_import.rs](src/mesh_text_import.rs)); `MtlDocument::materials_for_mixed_obj` and `into_mixed_obj_group` ([mtl.rs](src/mtl.rs)).
- [Pinned r188 static asset comparison](R188_ASSET_PARITY.md) lists actual counterparts, remaining unsupported boundaries and local validation status.

- `lutinrs_three::LUTImageLoader` — [src/lut.rs](src/lut.rs#L184), local RGBA volume/image strip; r188 source-only, no host I/O.

- `lutinrs_three::KTX2Exporter` — [src/ktx.rs](src/ktx.rs#L407), local uncompressed static U8 texture/mip writing; source-only.

### Solid SVG stroke entry points

- `lutinrs_three::SvgLineJoin` — [src/svg.rs](src/svg.rs#L18)
- `lutinrs_three::SvgLineCap` — [src/svg.rs](src/svg.rs#L20)
- `lutinrs_three::SvgStrokeStyle` — [src/svg.rs](src/svg.rs#L22)
- `lutinrs_three::SvgStrokedGeometry` — [src/svg.rs](src/svg.rs#L492)
- SVGLoader::get_stroke_style, create_fill_material, create_stroke_material, points_to_stroke, points_to_stroke_with_buffers; SvgPath/SvgDocument::stroked_geometries. See SVG_STATIC.md.

Array-layer texture descriptors: DataArrayTexture and CompressedArrayTexture expose `add_layer_update`, `clear_layer_updates`, and `pending_layer_updates`; uploading them is renderer-stage work.

Encoded image loader: `lutinrs_three::EncodedImageLoader`, `lutinrs_three::EncodedImageFormat` — [src/encoded_image.rs](src/encoded_image.rs). Dimension-inferred native bitmap, image texture, data texture, and six explicit cube faces; PNG/JPEG/TGA/HDR/EXR subset limits remain.

`lutinrs_three::MaterialCreator` — [src/mtl.rs](src/mtl.rs), named lazy immutable material cache, preload, authored indices and ordered-array contracts; MTLLoader::parse_creator supplies it using explicit resources.

`lutinrs_three::HDRCubeTextureLoader`, `lutinrs_three::HdrCubeDataType` — [src/encoded_image.rs](src/encoded_image.rs): six native linear HDR input faces, F32 default and no implicit mip generation; half-float is explicit unsupported.

Multi-scene static glTF: `lutinrs_three::GltfSceneInput`, `lutinrs_three::export_glb_scenes`, `lutinrs_three::export_gltf_json_scenes` — [src/glb.rs](src/glb.rs). Named scenes, shared resource tables, optional default index; statically borrowed independent scene values.

Multi-scene native import: `lutinrs_three::GltfSceneBundle`, `lutinrs_three::import_glb_scene_bundle`, `lutinrs_three::import_gltf_json_scene_bundle` — [src/import.rs](src/import.rs), all authored scenes and original catalog with aggregate native reader bounds.

`lutinrs_three::InstanceAttributeRecord`, `lutinrs_three::InstancedGeometryRecord` — [src/instanced_geometry_record.rs](src/instanced_geometry_record.rs), instance-rate typed geometry JSON via BufferGeometryLoader::parse_instanced_record and native packed output.

`lutinrs_three::ImageDataUrlEncoding` — [src/image_data_url.rs](src/image_data_url.rs), ImageUtils::get_data_url encodes native U8 gray/RGB/RGBA through existing local PNG/JPEG codecs and returns a bounded inline string.

`lutinrs_three::LocalAssetMatch`, `lutinrs_three::LocalAssetHandlerId`, `lutinrs_three::LocalAssetHandlerRegistry` — [src/local_asset_handlers.rs](src/local_asset_handlers.rs), typed explicit local parser routing and standalone native material/geometry type factories.

`lutinrs_three::VOXLoader`, `VoxDocument`, `VoxModel`, `VoxVoxel`, `VoxPalette`, `VoxError` — [src/vox.rs](src/vox.rs), bounded local MagicaVoxel model records and Red occupancy/RGBA volume data; no scene graph/mesh generation.

`lutinrs_three::ThreeTextureFormat`, `lutinrs_three::ThreeTextureType` — [src/texture_format_size.rs](src/texture_format_size.rs). TextureUtils checked one-level byte length from pinned r188 typed/numeric constants; no GPU support/format decoding implied.

`lutinrs_three::BitmapOptions`, `BitmapRegion`, `BitmapAlphaMode`, `EncodedBitmapLoader` — [src/bitmap_image.rs](src/bitmap_image.rs). Native decoded pixel crop/flip/alpha association with explicit sample-domain semantics; options replace previous settings.

`lutinrs_three::FileResponseType`, `FileResponseLoader`, `LocalFileResponse`, `LocalJsonDocument`, `LocalJsonView`, `LocalJsonKind` — [src/local_file_response.rs](src/local_file_response.rs), strict local binary/text/JSON response data views.

`lutinrs_three::GeometryAssetRecord` — [src/geometry_asset_record.rs](src/geometry_asset_record.rs), passive geometry record name/UUID/userData/authored sphere and finite legacy groups via BufferGeometryLoader::parse_asset_record; runtime bounds separately recomputed.

Source::to_three_json_encoded and ImageUtils::decode_data_url support explicit native 2D/cube PNG/JPEG inline image records; Source::from_three_json accepts those plus existing typed raw arrays, no external URL resolution.

Font::to_typeface_json and TTFLoader::parse_typeface_json export represented native outline/advance metrics to bounded typeface JSON, with no fabricated source font metadata.

`lutinrs_three::TextureAssetRecord` — [src/texture_asset_record.rs](src/texture_asset_record.rs), standalone authored texture/source IDs and read-only userData metadata roundtrip. Native Texture runtime remains unchanged.

`lutinrs_three::ObjSceneExportOptions` — [src/obj_scene_export.rs](src/obj_scene_export.rs) and OBJExporter::parse_scene_mixed, actual native world-space mixed static f/l/p export with explicit unsupported boundaries.

VoxModel::build_mesh_geometry/build_mesh and VoxDocument::build_mesh — [src/vox/mesh.rs](src/vox/mesh.rs), bounded native opaque exterior greedy same-palette face geometry, centered +Y-up coordinates and linear colors.

GLTFExporter::parse_scenes and parse_scenes_with_container_options reuse single-scene preflight on actual named scenes and write one combined GLB/JSON document, retaining original class options and explicit limits.

`lutinrs_three::XYZLoader` — [src/xyz.rs](src/xyz.rs), bounded local XYZ/XYZRGB point cloud parse, native typed geometry or Points output. [All direct r188 asset addon inventory](R188_ASSET_DIRECT_INVENTORY.md) tracks actual native correspondence and specialist/gated gaps.

TextureFit::apply_to_texture and TextureUtils::contain_texture/cover_texture/fill_texture apply actual repeat/offset to an existing native 2D UV descriptor; explicit matrix overrides and other fields are retained.

`lutinrs_three::LocalAssetLibrary` — [src/local_asset_library.rs](src/local_asset_library.rs), immutable local texture/material resource table with stable shared native handles, source ID/format cache and passive authoring metadata.

MeshStandardMaterial::to_three_json_record_with_textures — [src/material_texture_record.rs](src/material_texture_record.rs), ordinary material descriptor plus all 27 explicit registered texture UUID map fields, preserving scalar and user metadata.

`lutinrs_three::LocalAssetExportOptions` — [src/local_asset_library.rs](src/local_asset_library.rs) and LocalAssetLibrary::export_native, construct a bounded resource-only JSON collection from explicit native Source/Texture/Material UUID and Arc tables.

`lutinrs_three::export_three_json_with_resources` / Scene::to_three_json_with_resources — [src/three_json.rs](src/three_json.rs), actual static native Scene document with explicitly provided texture/source resource records and material UUID references.

Explicit Scene JSON resource export also preserves registered background/environment texture UUIDs supported by the existing importer; advanced nondefault scene state remains outside this static contract.

- Scene.js pinned r188 `Scene.toJSON` / ObjectLoader static scene fields: native JSON now preserves the existing background/environment intensity, XYZ rotation and background blurriness values (finite, intensity ≥0, blur 0..1, non-XYZ order rejected). Defaults omitted in native output and restored on read; nested Scene metadata is not silently flattened. No changes to environment lighting, filtering, PMREM, or render-path semantics. Source-only; local verification pending.

- r188 `GLTFLoader.js` assignExtrasToUserData and `GLTFExporter.js` serializeUserData: ordinary glTF material extras object now round-trips the native recursive MaterialUserValue map using the same bounded JSON conversion as MaterialLoader. Existing reserved lutinrsPhysical sheen fields remain separate and cannot be shadowed; object extras are data-only, primitive extras ignored as r188, arrays explicitly unsupported. Object3D node metadata remains its existing string-only native contract, no animation or runtime plugin execution. Source-only; local verification pending.

- r188 GLTFLoader/Exporter node extras: ordinary top-level string members now populate the existing bounded Object3D.user_data string map, with conflicting legacy lutinrsObject.userData values rejected. Native export emits ordinary strings plus the legacy namespaced map for old readers. Reserved lutinrsObject/lutinrsLight keys remain only in the private user map, never shadow internal metadata. Non-string ordinary node extras are not represented by the native string-only model and are ignored (no lossless arbitrary JSON claim); material extras use their separate recursive contract. Bundle budget accounts final admitted string map. No new scene fields or plugin behavior; source-only, local verification pending.

- r188 ObjectLoader parseImages/parseTextures/parseMaterials resource composition: native `ObjectLoader::parse_with_asset_library(bytes, &library)` now consumes already parsed static LocalAssetLibrary texture/material UUID tables, reusing immutable texture/source Arcs and sharing parsed material values during scene parsing. Supplied IDs override same-type embedded records before decoding (the pre-existing texture override rule); duplicate declarations in each document still reject, references missing in both tables and document reject. Native scene material values remain owned copies, so later edits do not affect the library. Existing parse/parse_with_textures remain available. This is a native typed resource adapter, not JS registered dynamic constructors, host fetch, or shared mutable scene identity. Source-only; local validation pending.

- Native shared offline library reference writer: Scene::to_three_json_with_asset_library / export_three_json_with_asset_library emit static scene, geometry and owned material records with texture UUID references but omit images/textures arrays. They require known library Arc identities, reject ambiguous texture registration/cross-type UUID or generated UUID collision, and never re-encode shared pixels. The document is intentionally not a standalone Three.js JSON asset: supply that exact local library via ObjectLoader::parse_with_asset_library. Scene-owned material values remain inline (no name-based material aliasing). Full self-contained export remains unchanged, no dynamic execution/host resolution. Source-only; local verification pending.

- ImageBitmapLoader.setOptions / browser createImageBitmap resizeWidth/resizeHeight: native BitmapOptions::apply_resized and EncodedBitmapLoader::parse_resized add explicit bounded nearest-pixel resize after existing crop/flip/alpha steps. One requested dimension preserves integer-rounded positive aspect ratio, both optional dimensions keep size, U8/U16/F32 selected texels and alpha copied exactly in sample domain, max 16,777,216 output texels before allocation. Existing public option record and parse behavior unchanged. Not browser resizeQuality/antialiased filtering, host color management, PMREM or GPU sampling; source-only, local validation pending.

- EXRLoader.js pinned r188 setupDecoder/setOutputFormat: native EXRLoader::parse_texture_format and ExrImage::to_texture_format now provide F32 Red/RG/RGBA projection from admitted existing channels. RGB(A)→Red/RG selects actual R/G; Y→RG repeats Y as upstream shouldExpand. Explicit ExrImage::to_texture_red/to_texture_rg use caller-named raw channels, require real full-length samples, bounded allocation. Existing default RGBA/Y+A behavior retained; the new format entry rejects Y/RY/BY chroma conversion (raw explicit projection still possible), no half-output storage/multipart/codec/PMREM changes. Source-only, local validation pending.

- Native procedural asset library constructor: LocalAssetLibrary::from_native reuses export_native raw-record validation and passive JSON parsing, validates static TextureAssetRecord/material records against the caller's original Source/Texture tables, then retains exact supplied Texture/Material Arcs rather than decoding another image or replacing resource identity. Source/texture/image/material UUID collision or pointer mismatch rejects; explicit lossy/encoded source options rejected (passive metadata allowed). Serializes/parses raw JSON records once and retains them for export; no claim of zero allocation/serialization, material hex quantization remains on disk. Enables procedural Scene values to immediately use to_three_json_with_asset_library without Arc mismatch. Existing parse/export behavior unchanged; source-only, local validation pending.
