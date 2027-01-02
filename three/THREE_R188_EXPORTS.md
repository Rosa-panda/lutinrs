# Three.js r188 public source export ledger

Pin: [official ef8cc6431ec0caea30aa9326dcf5d55d83f77391](https://github.com/mrdoob/three.js/tree/ef8cc6431ec0caea30aa9326dcf5d55d83f77391), MIT. Source symbol inventory, not behavior/test results. Existing Rust symbols are **partial** until verified. No unimplemented name is treated as complete. Full shader-node and TSL leaf inventory is tracked separately in [THREE_R188_TSL_EXPORTS.md](THREE_R188_TSL_EXPORTS.md).

## Three.Core.js (core, materials, geometries, curves, constants, attribute constructors)

| Source export | Source path | Rust status |
| --- | --- | --- |
| WebGLArrayRenderTarget | `src/renderers/WebGLArrayRenderTarget.js` | ArrayRenderTarget (CPU only; GPU #185 pending) |
| WebGL3DRenderTarget | `src/renderers/WebGL3DRenderTarget.js` | RenderTarget3D (CPU only; GPU #185 pending) |
| WebGLRenderTarget | `src/renderers/WebGLRenderTarget.js` | RenderTarget (CPU owned attachment only; GPU #185 pending) |
| WebXRController | `src/renderers/webxr/WebXRController.js` | #185 renderer pending |
| FogExp2 | `src/scenes/FogExp2.js` | `FogExp2` — partial implemented; method/backend parity not established |
| Fog | `src/scenes/Fog.js` | `Fog` — partial implemented; method/backend parity not established |
| Scene | `src/scenes/Scene.js` | `Scene` — partial implemented; method/backend parity not established |
| Sprite | `src/objects/Sprite.js` | `Sprite` — partial implemented; method/backend parity not established |
| LOD | `src/objects/LOD.js` | `LOD` — partial implemented; method/backend parity not established |
| SkinnedMesh | `src/objects/SkinnedMesh.js` | #184 animation pending |
| Skeleton | `src/objects/Skeleton.js` | #184 animation pending |
| Bone | `src/objects/Bone.js` | #184 animation pending |
| Mesh | `src/objects/Mesh.js` | `Mesh` — partial implemented; method/backend parity not established |
| InstancedMesh | `src/objects/InstancedMesh.js` | `InstancedMesh` — partial implemented; method/backend parity not established |
| BatchedMesh | `src/objects/BatchedMesh.js` | `BatchedMesh` — partial implemented; method/backend parity not established |
| LineSegments | `src/objects/LineSegments.js` | `LineSegments` — partial implemented; method/backend parity not established |
| LineLoop | `src/objects/LineLoop.js` | `LineLoop` — partial implemented; method/backend parity not established |
| Line | `src/objects/Line.js` | `Line` — partial implemented; method/backend parity not established |
| Points | `src/objects/Points.js` | `Points` — partial implemented; method/backend parity not established |
| Group | `src/objects/Group.js` | `Group` — partial implemented; method/backend parity not established |
| VideoTexture | `src/textures/VideoTexture.js` | `VideoTexture` — partial implemented; method/backend parity not established |
| VideoFrameTexture | `src/textures/VideoFrameTexture.js` | `VideoFrameTexture` — partial implemented; method/backend parity not established |
| FramebufferTexture | `src/textures/FramebufferTexture.js` | `FramebufferTexture` — partial implemented; method/backend parity not established |
| DataTexture | `src/textures/DataTexture.js` | `DataTexture` — partial implemented; method/backend parity not established |
| DataArrayTexture | `src/textures/DataArrayTexture.js` | `DataArrayTexture` — partial implemented; method/backend parity not established |
| Data3DTexture | `src/textures/Data3DTexture.js` | `Data3DTexture` — partial implemented; method/backend parity not established |
| CompressedTexture | `src/textures/CompressedTexture.js` | `CompressedTexture` — partial implemented; method/backend parity not established |
| CompressedArrayTexture | `src/textures/CompressedArrayTexture.js` | `CompressedArrayTexture` — partial implemented; method/backend parity not established |
| CompressedCubeTexture | `src/textures/CompressedCubeTexture.js` | `CompressedCubeTexture` — partial implemented; method/backend parity not established |
| CubeTexture | `src/textures/CubeTexture.js` | `CubeTexture` — partial implemented; method/backend parity not established |
| CanvasTexture | `src/textures/CanvasTexture.js` | `CanvasTexture` — partial implemented; method/backend parity not established |
| HTMLTexture | `src/textures/HTMLTexture.js` | `HTMLTexture` — partial implemented; method/backend parity not established |
| DepthTexture | `src/textures/DepthTexture.js` | `DepthTexture` — partial implemented; method/backend parity not established |
| CubeDepthTexture | `src/textures/CubeDepthTexture.js` | `CubeDepthTexture` — partial implemented; method/backend parity not established |
| ExternalTexture | `src/textures/ExternalTexture.js` | `ExternalTexture` — partial implemented; method/backend parity not established |
| Texture | `src/textures/Texture.js` | `Texture` — partial implemented; method/backend parity not established |
| TextureSource | `src/textures/TextureSource.js` | `TextureSource` — partial implemented; method/backend parity not established |
| Source | `src/textures/TextureSource.js` | `Source` — partial implemented; method/backend parity not established |
| AnimationLoader | `src/loaders/AnimationLoader.js` | #184 animation pending |
| CompressedTextureLoader | `src/loaders/CompressedTextureLoader.js` | `CompressedTextureLoader` — partial implemented; method/backend parity not established |
| CubeTextureLoader | `src/loaders/CubeTextureLoader.js` | `CubeTextureLoader` — partial implemented; method/backend parity not established |
| DataTextureLoader | `src/loaders/DataTextureLoader.js` | `DataTextureLoader` — partial implemented; method/backend parity not established |
| TextureLoader | `src/loaders/TextureLoader.js` | `TextureLoader` — partial implemented; method/backend parity not established |
| ObjectLoader | `src/loaders/ObjectLoader.js` | `ObjectLoader` — partial implemented; method/backend parity not established |
| MaterialLoader | `src/loaders/MaterialLoader.js` | `MaterialLoader` — partial implemented; method/backend parity not established |
| BufferGeometryLoader | `src/loaders/BufferGeometryLoader.js` | `BufferGeometryLoader` — partial implemented; method/backend parity not established |
| DefaultLoadingManager | `src/loaders/LoadingManager.js` | explicit `LoadingManager` per owner (no mutable global) |
| LoadingManager | `src/loaders/LoadingManager.js` | `LoadingManager` — partial implemented; method/backend parity not established |
| ImageLoader | `src/loaders/ImageLoader.js` | `ImageLoader` — partial implemented; method/backend parity not established |
| ImageBitmapLoader | `src/loaders/ImageBitmapLoader.js` | `ImageBitmapLoader` — partial implemented; method/backend parity not established |
| FileLoader | `src/loaders/FileLoader.js` | `FileLoader` — partial implemented; method/backend parity not established |
| Loader | `src/loaders/Loader.js` | `Loader` — partial implemented; method/backend parity not established |
| LoaderUtils | `src/loaders/LoaderUtils.js` | `LoaderUtils` — partial implemented; method/backend parity not established |
| Cache | `src/loaders/Cache.js` | `Cache` — partial implemented; method/backend parity not established |
| AudioLoader | `src/loaders/AudioLoader.js` | platform/general audio data contract pending |
| SpotLight | `src/lights/SpotLight.js` | `SpotLight` — partial implemented; method/backend parity not established |
| PointLight | `src/lights/PointLight.js` | `PointLight` — partial implemented; method/backend parity not established |
| RectAreaLight | `src/lights/RectAreaLight.js` | `RectAreaLight` — partial implemented; method/backend parity not established |
| HemisphereLight | `src/lights/HemisphereLight.js` | `HemisphereLight` — partial implemented; method/backend parity not established |
| DirectionalLight | `src/lights/DirectionalLight.js` | `DirectionalLight` — partial implemented; method/backend parity not established |
| AmbientLight | `src/lights/AmbientLight.js` | `AmbientLight` — partial implemented; method/backend parity not established |
| Light | `src/lights/Light.js` | `Light` — partial implemented; method/backend parity not established |
| LightShadow | `src/lights/LightShadow.js` | `LightShadow` — partial implemented; method/backend parity not established |
| LightProbe | `src/lights/LightProbe.js` | `LightProbe` — partial implemented; method/backend parity not established |
| StereoCamera | `src/cameras/StereoCamera.js` | `StereoCamera` — partial implemented; method/backend parity not established |
| PerspectiveCamera | `src/cameras/PerspectiveCamera.js` | `PerspectiveCamera` — partial implemented; method/backend parity not established |
| OrthographicCamera | `src/cameras/OrthographicCamera.js` | `OrthographicCamera` — partial implemented; method/backend parity not established |
| CubeCamera | `src/cameras/CubeCamera.js` | `CubeCamera` — partial implemented; method/backend parity not established |
| ArrayCamera | `src/cameras/ArrayCamera.js` | `ArrayCamera` — partial implemented; method/backend parity not established |
| Camera | `src/cameras/Camera.js` | `Camera` — partial implemented; method/backend parity not established |
| AudioListener | `src/audio/AudioListener.js` | platform/general audio data contract pending |
| PositionalAudio | `src/audio/PositionalAudio.js` | platform/general audio data contract pending |
| AudioContext | `src/audio/AudioContext.js` | platform/general audio data contract pending |
| AudioAnalyser | `src/audio/AudioAnalyser.js` | platform/general audio data contract pending |
| Audio | `src/audio/Audio.js` | platform/general audio data contract pending |
| VectorKeyframeTrack | `src/animation/tracks/VectorKeyframeTrack.js` | #184 animation pending |
| StringKeyframeTrack | `src/animation/tracks/StringKeyframeTrack.js` | #184 animation pending |
| QuaternionKeyframeTrack | `src/animation/tracks/QuaternionKeyframeTrack.js` | #184 animation pending |
| NumberKeyframeTrack | `src/animation/tracks/NumberKeyframeTrack.js` | #184 animation pending |
| ColorKeyframeTrack | `src/animation/tracks/ColorKeyframeTrack.js` | #184 animation pending |
| BooleanKeyframeTrack | `src/animation/tracks/BooleanKeyframeTrack.js` | #184 animation pending |
| PropertyMixer | `src/animation/PropertyMixer.js` | #184 animation pending |
| PropertyBinding | `src/animation/PropertyBinding.js` | #184 animation pending |
| KeyframeTrack | `src/animation/KeyframeTrack.js` | #184 animation pending |
| AnimationUtils | `src/animation/AnimationUtils.js` | #184 animation pending |
| AnimationObjectGroup | `src/animation/AnimationObjectGroup.js` | #184 animation pending |
| AnimationMixer | `src/animation/AnimationMixer.js` | #184 animation pending |
| AnimationClip | `src/animation/AnimationClip.js` | #184 animation pending |
| AnimationAction | `src/animation/AnimationAction.js` | #184 animation pending |
| RenderTarget | `src/core/RenderTarget.js` | `RenderTarget` — partial implemented; method/backend parity not established |
| RenderTarget3D | `src/core/RenderTarget3D.js` | `RenderTarget3D` — partial implemented; method/backend parity not established |
| Uniform | `src/core/Uniform.js` | `Uniform` — partial implemented; method/backend parity not established |
| UniformsGroup | `src/core/UniformsGroup.js` | `UniformsGroup` — partial implemented; method/backend parity not established |
| InstancedBufferGeometry | `src/core/InstancedBufferGeometry.js` | `InstancedBufferGeometry` — partial implemented; method/backend parity not established |
| BufferGeometry | `src/core/BufferGeometry.js` | `BufferGeometry` — partial implemented; method/backend parity not established |
| InterleavedBufferAttribute | `src/core/InterleavedBufferAttribute.js` | `InterleavedBufferAttribute` — partial implemented; method/backend parity not established |
| InstancedInterleavedBuffer | `src/core/InstancedInterleavedBuffer.js` | `InstancedInterleavedBuffer` — partial implemented; method/backend parity not established |
| InterleavedBuffer | `src/core/InterleavedBuffer.js` | `InterleavedBuffer` — partial implemented; method/backend parity not established |
| InstancedBufferAttribute | `src/core/InstancedBufferAttribute.js` | `InstancedBufferAttribute` — partial implemented; method/backend parity not established |
| GLBufferAttribute | `src/core/GLBufferAttribute.js` | #185 renderer pending |
| Object3D | `src/core/Object3D.js` | `Object3D` — partial implemented; method/backend parity not established |
| Raycaster | `src/core/Raycaster.js` | `Raycaster` — partial implemented; method/backend parity not established |
| Layers | `src/core/Layers.js` | `Layers` — partial implemented; method/backend parity not established |
| EventDispatcher | `src/core/EventDispatcher.js` | `EventDispatcher` — partial implemented; method/backend parity not established |
| Clock | `src/core/Clock.js` | `Clock` — partial implemented; method/backend parity not established |
| Timer | `src/core/Timer.js` | `Timer` — partial implemented; method/backend parity not established |
| QuaternionLinearInterpolant | `src/math/interpolants/QuaternionLinearInterpolant.js` | #184 animation pending |
| LinearInterpolant | `src/math/interpolants/LinearInterpolant.js` | #184 animation pending |
| DiscreteInterpolant | `src/math/interpolants/DiscreteInterpolant.js` | #184 animation pending |
| CubicInterpolant | `src/math/interpolants/CubicInterpolant.js` | #184 animation pending |
| BezierInterpolant | `src/math/interpolants/BezierInterpolant.js` | #184 animation pending |
| Interpolant | `src/math/Interpolant.js` | #182 foundational pending |
| Triangle | `src/math/Triangle.js` | `Triangle` — partial implemented; method/backend parity not established |
| MathUtils | `src/math/MathUtils.js` | `MathUtils` — partial implemented; method/backend parity not established |
| Spherical | `src/math/Spherical.js` | `Spherical` — partial implemented; method/backend parity not established |
| Cylindrical | `src/math/Cylindrical.js` | `Cylindrical` — partial implemented; method/backend parity not established |
| Plane | `src/math/Plane.js` | `Plane` — partial implemented; method/backend parity not established |
| Frustum | `src/math/Frustum.js` | `Frustum` — partial implemented; method/backend parity not established |
| FrustumArray | `src/math/FrustumArray.js` | `FrustumArray` — partial implemented; method/backend parity not established |
| Sphere | `src/math/Sphere.js` | `Sphere` — partial implemented; method/backend parity not established |
| Ray | `src/math/Ray.js` | `Ray` — partial implemented; method/backend parity not established |
| Matrix4 | `src/math/Matrix4.js` | `Matrix4` — partial implemented; method/backend parity not established |
| Matrix3 | `src/math/Matrix3.js` | `Matrix3` — partial implemented; method/backend parity not established |
| Matrix2 | `src/math/Matrix2.js` | `Matrix2` — partial implemented; method/backend parity not established |
| Box3 | `src/math/Box3.js` | `Box3` — partial implemented; method/backend parity not established |
| Box2 | `src/math/Box2.js` | `Box2` — partial implemented; method/backend parity not established |
| Line3 | `src/math/Line3.js` | `Line3` — partial implemented; method/backend parity not established |
| Euler | `src/math/Euler.js` | `Euler` — partial implemented; method/backend parity not established |
| Vector4 | `src/math/Vector4.js` | `Vector4` — partial implemented; method/backend parity not established |
| Vector3 | `src/math/Vector3.js` | `Vector3` — partial implemented; method/backend parity not established |
| Vector2 | `src/math/Vector2.js` | `Vector2` — partial implemented; method/backend parity not established |
| Quaternion | `src/math/Quaternion.js` | `Quaternion` — partial implemented; method/backend parity not established |
| Color | `src/math/Color.js` | `Color` — partial implemented; method/backend parity not established |
| ColorManagement | `src/math/ColorManagement.js` | `ColorManagement` — partial implemented; method/backend parity not established |
| SphericalHarmonics3 | `src/math/SphericalHarmonics3.js` | `SphericalHarmonics3` — partial implemented; method/backend parity not established |
| SpotLightHelper | `src/helpers/SpotLightHelper.js` | `SpotLightHelper` — partial implemented; method/backend parity not established |
| SkeletonHelper | `src/helpers/SkeletonHelper.js` | #184 animation pending |
| PointLightHelper | `src/helpers/PointLightHelper.js` | `PointLightHelper` — partial implemented; method/backend parity not established |
| HemisphereLightHelper | `src/helpers/HemisphereLightHelper.js` | `HemisphereLightHelper` — partial implemented; method/backend parity not established |
| GridHelper | `src/helpers/GridHelper.js` | `GridHelper` — partial implemented; method/backend parity not established |
| PolarGridHelper | `src/helpers/PolarGridHelper.js` | `PolarGridHelper` — partial implemented; method/backend parity not established |
| DirectionalLightHelper | `src/helpers/DirectionalLightHelper.js` | `DirectionalLightHelper` — partial implemented; method/backend parity not established |
| CameraHelper | `src/helpers/CameraHelper.js` | `CameraHelper` — partial implemented; method/backend parity not established |
| BoxHelper | `src/helpers/BoxHelper.js` | `BoxHelper` — partial implemented; method/backend parity not established |
| Box3Helper | `src/helpers/Box3Helper.js` | `Box3Helper` — partial implemented; method/backend parity not established |
| PlaneHelper | `src/helpers/PlaneHelper.js` | `PlaneHelper` — partial implemented; method/backend parity not established |
| ArrowHelper | `src/helpers/ArrowHelper.js` | `ArrowHelper` — partial implemented; method/backend parity not established |
| AxesHelper | `src/helpers/AxesHelper.js` | `AxesHelper` — partial implemented; method/backend parity not established |
| Shape | `src/extras/core/Shape.js` | `Shape` — partial implemented; method/backend parity not established |
| Path | `src/extras/core/Path.js` | `Path` — partial implemented; method/backend parity not established |
| ShapePath | `src/extras/core/ShapePath.js` | `ShapePath` — partial implemented; method/backend parity not established |
| CurvePath | `src/extras/core/CurvePath.js` | `CurvePath` — partial implemented; method/backend parity not established |
| Curve | `src/extras/core/Curve.js` | `Curve` — partial implemented; method/backend parity not established |
| Controls | `src/extras/Controls.js` | app event/control contracts pending |
| DataUtils | `src/extras/DataUtils.js` | `DataUtils` — partial implemented; method/backend parity not established |
| ImageUtils | `src/extras/ImageUtils.js` | `ImageUtils` — partial implemented; method/backend parity not established |
| ShapeUtils | `src/extras/ShapeUtils.js` | `ShapeUtils` — partial implemented; method/backend parity not established |
| TextureUtils | `src/extras/TextureUtils.js` | `TextureUtils` — partial implemented; method/backend parity not established |
| createCanvasElement | `src/utils.js` | native image/target data instead; browser-specific pending |
| setConsoleFunction | `src/utils.js` | #182 foundational pending |
| getConsoleFunction | `src/utils.js` | #182 foundational pending |
| log | `src/utils.js` | #182 foundational pending |
| warn | `src/utils.js` | #182 foundational pending |
| error | `src/utils.js` | #182 foundational pending |
| warnOnce | `src/utils.js` | #182 foundational pending |
| * | `src/geometries/BoxGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/CapsuleGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/CircleGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/ConeGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/CylinderGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/DodecahedronGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/EdgesGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/ExtrudeGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/IcosahedronGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/LatheGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/OctahedronGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/PlaneGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/PolyhedronGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/RingGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/ShapeGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/SphereGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/TetrahedronGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/TorusGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/TorusKnotGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/TubeGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| * | `src/geometries/WireframeGeometry.js` | wildcard leaf unavailable/unresolved; pending |
| ShadowMaterial | `src/materials/Materials.js` | `ShadowMaterial` — partial implemented; method/backend parity not established |
| SpriteMaterial | `src/materials/Materials.js` | `SpriteMaterial` — partial implemented; method/backend parity not established |
| RawShaderMaterial | `src/materials/Materials.js` | `RawShaderMaterial` — partial implemented; method/backend parity not established |
| ShaderMaterial | `src/materials/Materials.js` | `ShaderMaterial` — partial implemented; method/backend parity not established |
| PointsMaterial | `src/materials/Materials.js` | `PointsMaterial` — partial implemented; method/backend parity not established |
| MeshPhysicalMaterial | `src/materials/Materials.js` | `MeshPhysicalMaterial` — partial implemented; method/backend parity not established |
| MeshStandardMaterial | `src/materials/Materials.js` | `MeshStandardMaterial` — partial implemented; method/backend parity not established |
| MeshPhongMaterial | `src/materials/Materials.js` | `MeshPhongMaterial` — partial implemented; method/backend parity not established |
| MeshToonMaterial | `src/materials/Materials.js` | `MeshToonMaterial` — partial implemented; method/backend parity not established |
| MeshNormalMaterial | `src/materials/Materials.js` | `MeshNormalMaterial` — partial implemented; method/backend parity not established |
| MeshLambertMaterial | `src/materials/Materials.js` | `MeshLambertMaterial` — partial implemented; method/backend parity not established |
| MeshDepthMaterial | `src/materials/Materials.js` | `MeshDepthMaterial` — partial implemented; method/backend parity not established |
| MeshDistanceMaterial | `src/materials/Materials.js` | `MeshDistanceMaterial` — partial implemented; method/backend parity not established |
| MeshBasicMaterial | `src/materials/Materials.js` | `MeshBasicMaterial` — partial implemented; method/backend parity not established |
| MeshMatcapMaterial | `src/materials/Materials.js` | `MeshMatcapMaterial` — partial implemented; method/backend parity not established |
| LineDashedMaterial | `src/materials/Materials.js` | `LineDashedMaterial` — partial implemented; method/backend parity not established |
| LineBasicMaterial | `src/materials/Materials.js` | `LineBasicMaterial` — partial implemented; method/backend parity not established |
| Material | `src/materials/Materials.js` | `Material` — partial implemented; method/backend parity not established |
| Float32BufferAttribute | `src/core/BufferAttribute.js` | `Float32BufferAttribute` — partial implemented; method/backend parity not established |
| Float16BufferAttribute | `src/core/BufferAttribute.js` | `Float16BufferAttribute` — partial implemented; method/backend parity not established |
| Uint32BufferAttribute | `src/core/BufferAttribute.js` | `Uint32BufferAttribute` — partial implemented; method/backend parity not established |
| Int32BufferAttribute | `src/core/BufferAttribute.js` | `Int32BufferAttribute` — partial implemented; method/backend parity not established |
| Uint16BufferAttribute | `src/core/BufferAttribute.js` | `Uint16BufferAttribute` — partial implemented; method/backend parity not established |
| Int16BufferAttribute | `src/core/BufferAttribute.js` | `Int16BufferAttribute` — partial implemented; method/backend parity not established |
| Uint8ClampedBufferAttribute | `src/core/BufferAttribute.js` | `Uint8ClampedBufferAttribute` — partial implemented; method/backend parity not established |
| Uint8BufferAttribute | `src/core/BufferAttribute.js` | `Uint8BufferAttribute` — partial implemented; method/backend parity not established |
| Int8BufferAttribute | `src/core/BufferAttribute.js` | `Int8BufferAttribute` — partial implemented; method/backend parity not established |
| BufferAttribute | `src/core/BufferAttribute.js` | `BufferAttribute` — partial implemented; method/backend parity not established |
| ArcCurve | `src/extras/curves/ArcCurve.js` | `ArcCurve` — partial implemented; method/backend parity not established |
| CatmullRomCurve3 | `src/extras/curves/CatmullRomCurve3.js` | `CatmullRomCurve3` — partial implemented; method/backend parity not established |
| CubicBezierCurve | `src/extras/curves/CubicBezierCurve.js` | `CubicBezierCurve` — partial implemented; method/backend parity not established |
| CubicBezierCurve3 | `src/extras/curves/CubicBezierCurve3.js` | `CubicBezierCurve3` — partial implemented; method/backend parity not established |
| EllipseCurve | `src/extras/curves/EllipseCurve.js` | `EllipseCurve` — partial implemented; method/backend parity not established |
| LineCurve | `src/extras/curves/LineCurve.js` | `LineCurve` — partial implemented; method/backend parity not established |
| LineCurve3 | `src/extras/curves/LineCurve3.js` | `LineCurve3` — partial implemented; method/backend parity not established |
| QuadraticBezierCurve | `src/extras/curves/QuadraticBezierCurve.js` | `QuadraticBezierCurve` — partial implemented; method/backend parity not established |
| QuadraticBezierCurve3 | `src/extras/curves/QuadraticBezierCurve3.js` | `QuadraticBezierCurve3` — partial implemented; method/backend parity not established |
| SplineCurve | `src/extras/curves/SplineCurve.js` | `SplineCurve` — partial implemented; method/backend parity not established |
| REVISION | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| MOUSE | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| TOUCH | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| CullFaceNone | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| CullFaceBack | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| CullFaceFront | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| CullFaceFrontBack | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| BasicShadowMap | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| PCFShadowMap | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| PCFSoftShadowMap | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| VSMShadowMap | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| FrontSide | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| BackSide | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DoubleSide | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NoBlending | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NormalBlending | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AdditiveBlending | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SubtractiveBlending | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| MultiplyBlending | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| CustomBlending | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| MaterialBlending | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AddEquation | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SubtractEquation | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ReverseSubtractEquation | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| MinEquation | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| MaxEquation | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ZeroFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| OneFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SrcColorFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| OneMinusSrcColorFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SrcAlphaFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| OneMinusSrcAlphaFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DstAlphaFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| OneMinusDstAlphaFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DstColorFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| OneMinusDstColorFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SrcAlphaSaturateFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ConstantColorFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| OneMinusConstantColorFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ConstantAlphaFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| OneMinusConstantAlphaFactor | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NeverDepth | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AlwaysDepth | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LessDepth | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LessEqualDepth | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| EqualDepth | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| GreaterEqualDepth | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| GreaterDepth | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NotEqualDepth | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| MultiplyOperation | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| MixOperation | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AddOperation | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NoToneMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LinearToneMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ReinhardToneMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| CineonToneMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ACESFilmicToneMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| CustomToneMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AgXToneMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NeutralToneMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AttachedBindMode | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DetachedBindMode | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| UVMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| CubeReflectionMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| CubeRefractionMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| EquirectangularReflectionMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| EquirectangularRefractionMapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RepeatWrapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ClampToEdgeWrapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| MirroredRepeatWrapping | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NearestFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NearestMipmapNearestFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NearestMipMapNearestFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NearestMipmapLinearFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NearestMipMapLinearFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LinearFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LinearMipmapNearestFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LinearMipMapNearestFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LinearMipmapLinearFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LinearMipMapLinearFilter | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| UnsignedByteType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ByteType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ShortType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| UnsignedShortType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| IntType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| UnsignedIntType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| FloatType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| HalfFloatType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| UnsignedShort4444Type | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| UnsignedShort5551Type | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| UnsignedInt248Type | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| UnsignedInt5999Type | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| UnsignedInt101111Type | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AlphaFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBAFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DepthFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DepthStencilFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RedFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RedIntegerFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGIntegerFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBIntegerFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBAIntegerFormat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGB_S3TC_DXT1_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_S3TC_DXT1_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_S3TC_DXT3_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_S3TC_DXT5_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGB_PVRTC_4BPPV1_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGB_PVRTC_2BPPV1_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_PVRTC_4BPPV1_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_PVRTC_2BPPV1_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGB_ETC1_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGB_ETC2_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ETC2_EAC_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| R11_EAC_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SIGNED_R11_EAC_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RG11_EAC_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SIGNED_RG11_EAC_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_4x4_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_5x4_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_5x5_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_6x5_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_6x6_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_8x5_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_8x6_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_8x8_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_10x5_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_10x6_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_10x8_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_10x10_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_12x10_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_ASTC_12x12_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBA_BPTC_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGB_BPTC_SIGNED_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGB_BPTC_UNSIGNED_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RED_RGTC1_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SIGNED_RED_RGTC1_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RED_GREEN_RGTC2_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SIGNED_RED_GREEN_RGTC2_Format | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LoopOnce | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LoopRepeat | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LoopPingPong | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| InterpolateDiscrete | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| InterpolateLinear | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| InterpolateSmooth | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| InterpolateBezier | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ZeroCurvatureEnding | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ZeroSlopeEnding | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| WrapAroundEnding | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NormalAnimationBlendMode | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AdditiveAnimationBlendMode | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| TrianglesDrawMode | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| TriangleStripDrawMode | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| TriangleFanDrawMode | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| BasicDepthPacking | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBADepthPacking | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGBDepthPacking | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RGDepthPacking | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| TangentSpaceNormalMap | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ObjectSpaceNormalMap | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NoColorSpace | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SRGBColorSpace | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LinearSRGBColorSpace | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LinearTransfer | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| SRGBTransfer | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NoNormalPacking | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NormalRGPacking | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NormalGAPacking | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ZeroStencilOp | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| KeepStencilOp | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| ReplaceStencilOp | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| IncrementStencilOp | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DecrementStencilOp | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| IncrementWrapStencilOp | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DecrementWrapStencilOp | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| InvertStencilOp | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NeverStencilFunc | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LessStencilFunc | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| EqualStencilFunc | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LessEqualStencilFunc | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| GreaterStencilFunc | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NotEqualStencilFunc | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| GreaterEqualStencilFunc | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AlwaysStencilFunc | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NeverCompare | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LessCompare | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| EqualCompare | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| LessEqualCompare | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| GreaterCompare | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| NotEqualCompare | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| GreaterEqualCompare | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| AlwaysCompare | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| StaticDrawUsage | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DynamicDrawUsage | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| StreamDrawUsage | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| StaticReadUsage | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DynamicReadUsage | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| StreamReadUsage | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| StaticCopyUsage | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| DynamicCopyUsage | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| StreamCopyUsage | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| GLSL1 | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| GLSL3 | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| WebGLCoordinateSystem | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| WebGPUCoordinateSystem | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| TimestampQuery | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| InterpolationSamplingType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| InterpolationSamplingMode | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| Compatibility | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| RenderObjectRefreshType | `src/constants.js` | typed Rust enums/values where present; exact constant mapping pending |
| * | `src/Three.Legacy.js` | wildcard leaf unavailable/unresolved; pending |
## Additional WebGL barrel

| Source export | Source path | Rust status |
| --- | --- | --- |
| WebGLRenderer | `src/renderers/WebGLRenderer.js` | #185 renderer pending |
| WebGLCubeRenderTarget | `src/renderers/WebGLCubeRenderTarget.js` | CubeRenderTarget (CPU only; GPU #185 pending) |
| ShaderLib | `src/renderers/shaders/ShaderLib.js` | #185 renderer pending |
| UniformsLib | `src/renderers/shaders/UniformsLib.js` | #185 renderer pending |
| UniformsUtils | `src/renderers/shaders/UniformsUtils.js` | #185 renderer pending |
| ShaderChunk | `src/renderers/shaders/ShaderChunk.js` | #185 renderer pending |
| PMREMGenerator | `src/extras/PMREMGenerator.js` | #185 renderer pending |
| WebGLUtils | `src/renderers/webgl/WebGLUtils.js` | #185 renderer pending |
## Additional WebGPU barrel

| Source export | Source path | Rust status |
| --- | --- | --- |
| WebGPURenderer | `src/renderers/webgpu/WebGPURenderer.js` | #185 renderer pending |
| WebGPUBackend | `src/renderers/webgpu/WebGPUBackend.js` | #185 renderer pending |
| WebGLBackend | `src/renderers/webgl-fallback/WebGLBackend.js` | #185 renderer pending |
| Renderer | `src/renderers/common/Renderer.js` | #185 renderer pending |
| Backend | `src/renderers/common/Backend.js` | #185 renderer pending |
| WebGLCapabilities | `src/renderers/webgl-fallback/utils/WebGLCapabilities.js` | #185 renderer pending |
| Lighting | `src/renderers/common/Lighting.js` | #185 renderer pending |
| StandardDrawingPipeline | `src/renderers/common/StandardDrawingPipeline.js` | #185 renderer pending |
| BundleGroup | `src/renderers/common/BundleGroup.js` | #185 renderer pending |
| QuadMesh | `src/renderers/common/QuadMesh.js` | #185 renderer pending |
| PMREMGenerator | `src/renderers/common/extras/PMREMGenerator.js` | #185 renderer pending |
| RenderPipeline | `src/renderers/common/RenderPipeline.js` | #185 renderer pending |
| DirectRenderPipeline | `src/renderers/common/DirectRenderPipeline.js` | #185 renderer pending |
| PostProcessing | `src/renderers/common/PostProcessing.js` | #185 renderer pending |
| ReadbackBuffer | `src/renderers/common/ReadbackBuffer.js` | #185 renderer pending |
| CubeRenderTarget | `src/renderers/common/CubeRenderTarget.js` | `CubeRenderTarget` — partial implemented; method/backend parity not established |
| StorageTexture | `src/renderers/common/StorageTexture.js` | #185 renderer pending |
| Storage3DTexture | `src/renderers/common/Storage3DTexture.js` | #185 renderer pending |
| StorageArrayTexture | `src/renderers/common/StorageArrayTexture.js` | #185 renderer pending |
| StorageBufferAttribute | `src/renderers/common/StorageBufferAttribute.js` | #185 renderer pending |
| StorageInstancedBufferAttribute | `src/renderers/common/StorageInstancedBufferAttribute.js` | #185 renderer pending |
| IndirectStorageBufferAttribute | `src/renderers/common/IndirectStorageBufferAttribute.js` | #185 renderer pending |
| IESSpotLight | `src/lights/webgpu/IESSpotLight.js` | #182 native data and bounded CPU spot modulation; shader node pending |
| ProjectorLight | `src/lights/webgpu/ProjectorLight.js` | #182 native data and bounded CPU spot modulation; shader node pending |
| NodeLoader | `src/loaders/nodes/NodeLoader.js` | #185 renderer pending |
| NodeObjectLoader | `src/loaders/nodes/NodeObjectLoader.js` | #185 renderer pending |
| NodeMaterialLoader | `src/loaders/nodes/NodeMaterialLoader.js` | #185 renderer pending |
| InspectorBase | `src/renderers/common/InspectorBase.js` | #185 renderer pending |
| CanvasTarget | `src/renderers/common/CanvasTarget.js` | #185 renderer pending |
| BlendMode | `src/renderers/common/BlendMode.js` | #185 renderer pending |
| GPUTimer | `src/renderers/common/GPUTimer.js` | #185 renderer pending |
| GLSLNodeBuilder | `src/renderers/webgl-fallback/nodes/GLSLNodeBuilder.js` | #185 renderer pending |
| BasicNodeLibrary | `src/renderers/webgpu/nodes/BasicNodeLibrary.js` | #185 renderer pending |
| StandardNodeLibrary | `src/renderers/webgpu/nodes/StandardNodeLibrary.js` | #185 renderer pending |
| WGSLNodeBuilder | `src/renderers/webgpu/nodes/WGSLNodeBuilder.js` | #185 renderer pending |
| ClippingGroup | `src/objects/ClippingGroup.js` | `ClippingGroup` — partial implemented; method/backend parity not established |
| NodeMaterialObserver | `src/materials/nodes/manager/NodeMaterialObserver.js` | #185 renderer pending |
| NodeMaterial | `src/materials/nodes/NodeMaterial.js` | #185 renderer pending |
| NodeMaterialInstance | `src/materials/nodes/NodeMaterialInstance.js` | #185 renderer pending |
| LineBasicNodeMaterial | `src/materials/nodes/LineBasicNodeMaterial.js` | #185 renderer pending |
| LineDashedNodeMaterial | `src/materials/nodes/LineDashedNodeMaterial.js` | #185 renderer pending |
| Line2NodeMaterial | `src/materials/nodes/Line2NodeMaterial.js` | #185 renderer pending |
| MeshNormalNodeMaterial | `src/materials/nodes/MeshNormalNodeMaterial.js` | #185 renderer pending |
| MeshBasicNodeMaterial | `src/materials/nodes/MeshBasicNodeMaterial.js` | #185 renderer pending |
| MeshLambertNodeMaterial | `src/materials/nodes/MeshLambertNodeMaterial.js` | #185 renderer pending |
| MeshPhongNodeMaterial | `src/materials/nodes/MeshPhongNodeMaterial.js` | #185 renderer pending |
| MeshStandardNodeMaterial | `src/materials/nodes/MeshStandardNodeMaterial.js` | #185 renderer pending |
| MeshPhysicalNodeMaterial | `src/materials/nodes/MeshPhysicalNodeMaterial.js` | #185 renderer pending |
| MeshSSSNodeMaterial | `src/materials/nodes/MeshSSSNodeMaterial.js` | #185 renderer pending |
| MeshToonNodeMaterial | `src/materials/nodes/MeshToonNodeMaterial.js` | #185 renderer pending |
| MeshMatcapNodeMaterial | `src/materials/nodes/MeshMatcapNodeMaterial.js` | #185 renderer pending |
| PointsNodeMaterial | `src/materials/nodes/PointsNodeMaterial.js` | #185 renderer pending |
| SpriteNodeMaterial | `src/materials/nodes/SpriteNodeMaterial.js` | #185 renderer pending |
| ShadowNodeMaterial | `src/materials/nodes/ShadowNodeMaterial.js` | #185 renderer pending |
| VolumeNodeMaterial | `src/materials/nodes/VolumeNodeMaterial.js` | #185 renderer pending |
| RendererUtils | `src/renderers/common/RendererUtils.js` | #185 renderer pending |
| ArrayNode | `src/nodes/core/ArrayNode.js` | #185 renderer pending |
| AssignNode | `src/nodes/core/AssignNode.js` | #185 renderer pending |
| AttributeNode | `src/nodes/core/AttributeNode.js` | #185 renderer pending |
| BypassNode | `src/nodes/core/BypassNode.js` | #185 renderer pending |
| ConstNode | `src/nodes/core/ConstNode.js` | #185 renderer pending |
| ContextNode | `src/nodes/core/ContextNode.js` | #185 renderer pending |
| DeferredNode | `src/nodes/core/DeferredNode.js` | #185 renderer pending |
| IndexNode | `src/nodes/core/IndexNode.js` | #185 renderer pending |
| InputNode | `src/nodes/core/InputNode.js` | #185 renderer pending |
| InspectorNode | `src/nodes/core/InspectorNode.js` | #185 renderer pending |
| IsolateNode | `src/nodes/core/IsolateNode.js` | #185 renderer pending |
| LightingModel | `src/nodes/core/LightingModel.js` | #185 renderer pending |
| MRTNode | `src/nodes/core/MRTNode.js` | #185 renderer pending |
| Node | `src/nodes/core/Node.js` | #185 shader-node pending (same name is not an equivalent Rust type) |
| NodeAttribute | `src/nodes/core/NodeAttribute.js` | #185 renderer pending |
| NodeBuilder | `src/nodes/core/NodeBuilder.js` | #185 renderer pending |
| NodeCache | `src/nodes/core/NodeCache.js` | #185 renderer pending |
| NodeCode | `src/nodes/core/NodeCode.js` | #185 renderer pending |
| NodeError | `src/nodes/core/NodeError.js` | #185 renderer pending |
| NodeFrame | `src/nodes/core/NodeFrame.js` | #185 renderer pending |
| NodeFunctionInput | `src/nodes/core/NodeFunctionInput.js` | #185 renderer pending |
| NodeUniform | `src/nodes/core/NodeUniform.js` | #185 renderer pending |
| NodeVar | `src/nodes/core/NodeVar.js` | #185 renderer pending |
| NodeVarying | `src/nodes/core/NodeVarying.js` | #185 renderer pending |
| OutputStructNode | `src/nodes/core/OutputStructNode.js` | #185 renderer pending |
| OverrideContextNode | `src/nodes/core/OverrideContextNode.js` | #185 renderer pending |
| ParameterNode | `src/nodes/core/ParameterNode.js` | #185 renderer pending |
| PropertyNode | `src/nodes/core/PropertyNode.js` | #185 renderer pending |
| StackNode | `src/nodes/core/StackNode.js` | #185 renderer pending |
| StackTrace | `src/nodes/core/StackTrace.js` | #185 renderer pending |
| StructNode | `src/nodes/core/StructNode.js` | #185 renderer pending |
| StructTypeNode | `src/nodes/core/StructTypeNode.js` | #185 renderer pending |
| SubBuildNode | `src/nodes/core/SubBuildNode.js` | #185 renderer pending |
| TempNode | `src/nodes/core/TempNode.js` | #185 renderer pending |
| UniformGroupNode | `src/nodes/core/UniformGroupNode.js` | #185 renderer pending |
| UniformNode | `src/nodes/core/UniformNode.js` | #185 renderer pending |
| VarNode | `src/nodes/core/VarNode.js` | #185 renderer pending |
| VaryingNode | `src/nodes/core/VaryingNode.js` | #185 renderer pending |
| BufferAttributeNode | `src/nodes/accessors/BufferAttributeNode.js` | #185 renderer pending |
| BufferNode | `src/nodes/accessors/BufferNode.js` | #185 renderer pending |
| BuiltinNode | `src/nodes/accessors/BuiltinNode.js` | #185 renderer pending |
| ClippingNode | `src/nodes/accessors/ClippingNode.js` | #185 renderer pending |
| CubeTextureNode | `src/nodes/accessors/CubeTextureNode.js` | #185 renderer pending |
| MaterialNode | `src/nodes/accessors/MaterialNode.js` | #185 renderer pending |
| MaterialReferenceNode | `src/nodes/accessors/MaterialReferenceNode.js` | #185 renderer pending |
| ModelNode | `src/nodes/accessors/ModelNode.js` | #185 renderer pending |
| Object3DNode | `src/nodes/accessors/Object3DNode.js` | #185 renderer pending |
| PointUVNode | `src/nodes/accessors/PointUVNode.js` | #185 renderer pending |
| ReferenceAttributeNode | `src/nodes/accessors/ReferenceAttributeNode.js` | #185 renderer pending |
| ReferenceBaseNode | `src/nodes/accessors/ReferenceBaseNode.js` | #185 renderer pending |
| ReferenceNode | `src/nodes/accessors/ReferenceNode.js` | #185 renderer pending |
| RendererReferenceNode | `src/nodes/accessors/RendererReferenceNode.js` | #185 renderer pending |
| StorageBufferNode | `src/nodes/accessors/StorageBufferNode.js` | #185 renderer pending |
| StorageStructNode | `src/nodes/accessors/StorageStructNode.js` | #185 renderer pending |
| StorageTexture3DNode | `src/nodes/accessors/StorageTexture3DNode.js` | #185 renderer pending |
| StorageTextureNode | `src/nodes/accessors/StorageTextureNode.js` | #185 renderer pending |
| Texture3DNode | `src/nodes/accessors/Texture3DNode.js` | #185 renderer pending |
| TextureNode | `src/nodes/accessors/TextureNode.js` | #185 renderer pending |
| TextureSizeNode | `src/nodes/accessors/TextureSizeNode.js` | #185 renderer pending |
| UniformArrayNode | `src/nodes/accessors/UniformArrayNode.js` | #185 renderer pending |
| UserDataNode | `src/nodes/accessors/UserDataNode.js` | #185 renderer pending |
| VelocityNode | `src/nodes/accessors/VelocityNode.js` | #185 renderer pending |
| VertexColorNode | `src/nodes/accessors/VertexColorNode.js` | #185 renderer pending |
| CodeNode | `src/nodes/code/CodeNode.js` | #185 renderer pending |
| ExpressionNode | `src/nodes/code/ExpressionNode.js` | #185 renderer pending |
| FunctionCallNode | `src/nodes/code/FunctionCallNode.js` | #185 renderer pending |
| FunctionNode | `src/nodes/code/FunctionNode.js` | #185 renderer pending |
| BumpMapNode | `src/nodes/display/BumpMapNode.js` | #185 renderer pending |
| ColorSpaceNode | `src/nodes/display/ColorSpaceNode.js` | #185 renderer pending |
| FrontFacingNode | `src/nodes/display/FrontFacingNode.js` | #185 renderer pending |
| NormalMapNode | `src/nodes/display/NormalMapNode.js` | #185 renderer pending |
| PassNode | `src/nodes/display/PassNode.js` | #185 renderer pending |
| RenderOutputNode | `src/nodes/display/RenderOutputNode.js` | #185 renderer pending |
| ToneMappingNode | `src/nodes/display/ToneMappingNode.js` | #185 renderer pending |
| ToonOutlinePassNode | `src/nodes/display/ToonOutlinePassNode.js` | #185 renderer pending |
| ViewportDepthNode | `src/nodes/display/ViewportDepthNode.js` | #185 renderer pending |
| ViewportDepthTextureNode | `src/nodes/display/ViewportDepthTextureNode.js` | #185 renderer pending |
| ViewportSharedTextureNode | `src/nodes/display/ViewportSharedTextureNode.js` | #185 renderer pending |
| ViewportTextureNode | `src/nodes/display/ViewportTextureNode.js` | #185 renderer pending |
| RangeNode | `src/nodes/geometry/RangeNode.js` | #185 renderer pending |
| AtomicFunctionNode | `src/nodes/gpgpu/AtomicFunctionNode.js` | #185 renderer pending |
| BarrierNode | `src/nodes/gpgpu/BarrierNode.js` | #185 renderer pending |
| ComputeBuiltinNode | `src/nodes/gpgpu/ComputeBuiltinNode.js` | #185 renderer pending |
| ComputeNode | `src/nodes/gpgpu/ComputeNode.js` | #185 renderer pending |
| SubgroupFunctionNode | `src/nodes/gpgpu/SubgroupFunctionNode.js` | #185 renderer pending |
| WorkgroupInfoNode | `src/nodes/gpgpu/WorkgroupInfoNode.js` | #185 renderer pending |
| AmbientLightNode | `src/nodes/lighting/AmbientLightNode.js` | #185 renderer pending |
| AnalyticLightNode | `src/nodes/lighting/AnalyticLightNode.js` | #185 renderer pending |
| AONode | `src/nodes/lighting/AONode.js` | #185 renderer pending |
| BasicEnvironmentNode | `src/nodes/lighting/BasicEnvironmentNode.js` | #185 renderer pending |
| BasicLightMapNode | `src/nodes/lighting/BasicLightMapNode.js` | #185 renderer pending |
| DirectionalLightNode | `src/nodes/lighting/DirectionalLightNode.js` | #185 renderer pending |
| EnvironmentNode | `src/nodes/lighting/EnvironmentNode.js` | #185 renderer pending |
| HemisphereLightNode | `src/nodes/lighting/HemisphereLightNode.js` | #185 renderer pending |
| IESSpotLightNode | `src/nodes/lighting/IESSpotLightNode.js` | #185 renderer pending |
| IrradianceNode | `src/nodes/lighting/IrradianceNode.js` | #185 renderer pending |
| LightingContextNode | `src/nodes/lighting/LightingContextNode.js` | #185 renderer pending |
| LightingNode | `src/nodes/lighting/LightingNode.js` | #185 renderer pending |
| LightProbeNode | `src/nodes/lighting/LightProbeNode.js` | #185 renderer pending |
| LightsNode | `src/nodes/lighting/LightsNode.js` | #185 renderer pending |
| PointLightNode | `src/nodes/lighting/PointLightNode.js` | #185 renderer pending |
| PointShadowNode | `src/nodes/lighting/PointShadowNode.js` | #185 renderer pending |
| ProjectorLightNode | `src/nodes/lighting/ProjectorLightNode.js` | #185 renderer pending |
| RectAreaLightNode | `src/nodes/lighting/RectAreaLightNode.js` | #185 renderer pending |
| ShadowBaseNode | `src/nodes/lighting/ShadowBaseNode.js` | #185 renderer pending |
| ShadowNode | `src/nodes/lighting/ShadowNode.js` | #185 renderer pending |
| SpotLightNode | `src/nodes/lighting/SpotLightNode.js` | #185 renderer pending |
| BitcastNode | `src/nodes/math/BitcastNode.js` | #185 renderer pending |
| BitcountNode | `src/nodes/math/BitcountNode.js` | #185 renderer pending |
| ConditionalNode | `src/nodes/math/ConditionalNode.js` | #185 renderer pending |
| MathNode | `src/nodes/math/MathNode.js` | #185 renderer pending |
| OperatorNode | `src/nodes/math/OperatorNode.js` | #185 renderer pending |
| PackFloatNode | `src/nodes/math/PackFloatNode.js` | #185 renderer pending |
| Packed4x8IntegerNode | `src/nodes/math/Packed4x8IntegerNode.js` | #185 renderer pending |
| UnpackFloatNode | `src/nodes/math/UnpackFloatNode.js` | #185 renderer pending |
| GLSLNodeParser | `src/nodes/parsers/GLSLNodeParser.js` | #185 renderer pending |
| PMREMNode | `src/nodes/pmrem/PMREMNode.js` | #185 renderer pending |
| ArrayElementNode | `src/nodes/utils/ArrayElementNode.js` | #185 renderer pending |
| ConvertNode | `src/nodes/utils/ConvertNode.js` | #185 renderer pending |
| CubeMapNode | `src/nodes/utils/CubeMapNode.js` | #185 renderer pending |
| DebugNode | `src/nodes/utils/DebugNode.js` | #185 renderer pending |
| EventNode | `src/nodes/utils/EventNode.js` | #185 renderer pending |
| FlipNode | `src/nodes/utils/FlipNode.js` | #185 renderer pending |
| FunctionOverloadingNode | `src/nodes/utils/FunctionOverloadingNode.js` | #185 renderer pending |
| JoinNode | `src/nodes/utils/JoinNode.js` | #185 renderer pending |
| LoopNode | `src/nodes/utils/LoopNode.js` | #185 renderer pending |
| MaxMipLevelNode | `src/nodes/utils/MaxMipLevelNode.js` | #185 renderer pending |
| MemberNode | `src/nodes/utils/MemberNode.js` | #185 renderer pending |
| ReflectorNode | `src/nodes/utils/ReflectorNode.js` | #185 renderer pending |
| RotateNode | `src/nodes/utils/RotateNode.js` | #185 renderer pending |
| RTTNode | `src/nodes/utils/RTTNode.js` | #185 renderer pending |
| SampleNode | `src/nodes/utils/SampleNode.js` | #185 renderer pending |
| SetNode | `src/nodes/utils/SetNode.js` | #185 renderer pending |
| SplitNode | `src/nodes/utils/SplitNode.js` | #185 renderer pending |
| PhongLightingModel | `src/nodes/functions/PhongLightingModel.js` | #185 renderer pending |
| PhysicalLightingModel | `src/nodes/functions/PhysicalLightingModel.js` | #185 renderer pending |
| NodeShaderStage | `src/nodes/core/constants.js` | #185 renderer pending |
| NodeUpdateType | `src/nodes/core/constants.js` | #185 renderer pending |
| NodeType | `src/nodes/core/constants.js` | #185 renderer pending |
| NodeAccess | `src/nodes/core/constants.js` | #185 renderer pending |
| defaultShaderStages | `src/nodes/core/constants.js` | #185 renderer pending |
| defaultBuildStages | `src/nodes/core/constants.js` | #185 renderer pending |
| shaderStages | `src/nodes/core/constants.js` | #185 renderer pending |
| vectorComponents | `src/nodes/core/constants.js` | #185 renderer pending |
| NodeUtils | `src/nodes/core/NodeUtils.js` | #185 renderer pending |
| TSL | `src/Three.Nodes.js` | #182 foundational pending |

## Package exports (package.json)

- `.`: `{"import":"./build/three.module.js","require":"./build/three.cjs"}`. Rust package is a Cargo crate; JS build paths, browser bundles and wildcard subpath loading do not transfer verbatim.
- `./examples/fonts/*`: `./examples/fonts/*`. Rust package is a Cargo crate; JS build paths, browser bundles and wildcard subpath loading do not transfer verbatim.
- `./examples/jsm/*`: `./examples/jsm/*`. Rust package is a Cargo crate; JS build paths, browser bundles and wildcard subpath loading do not transfer verbatim.
- `./addons`: `./examples/jsm/Addons.js`. Rust package is a Cargo crate; JS build paths, browser bundles and wildcard subpath loading do not transfer verbatim.
- `./addons/*`: `./examples/jsm/*`. Rust package is a Cargo crate; JS build paths, browser bundles and wildcard subpath loading do not transfer verbatim.
- `./src/*`: `./src/*`. Rust package is a Cargo crate; JS build paths, browser bundles and wildcard subpath loading do not transfer verbatim.
- `./webgpu`: `./build/three.webgpu.js`. Rust package is a Cargo crate; JS build paths, browser bundles and wildcard subpath loading do not transfer verbatim.
- `./tsl`: `./build/three.tsl.js`. Rust package is a Cargo crate; JS build paths, browser bundles and wildcard subpath loading do not transfer verbatim.

## Addon barrel

[Separate addon inventory](THREE_R188_ADDONS_EXPORTS.md) covers native ordinary graphic/math/loader equivalents. Core GLTFLoader, OBJLoader, STLLoader named Rust implementations; RoundedBoxGeometry and additional studio/CSG facilities exist; no blanket addon compatibility. 
