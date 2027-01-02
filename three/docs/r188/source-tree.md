# r188 固定源码文件索引

所有文件路径来自 `git ls-tree -r --name-only ef8cc643... src`。未审即尚未逐项映射；部分仅表示已有具体符号表（并非整个文件完整）。平台/后端内部不在当前审查范围。

| r188 文件 | 核验状态 |
|---|---|
| `src/Three.Core.js` | 部分（[根导出表](root-exports.md)，后端门控） |
| `src/Three.Legacy.js` | 已实现（固定源文件无导出；[根表](root-exports.md)） |
| `src/Three.Nodes.js` | 后续门控（[根导出边界](root-exports.md)） |
| `src/Three.TSL.js` | 后续门控（[根导出边界](root-exports.md)） |
| `src/Three.WebGPU.js` | 部分（[根导出表](root-exports.md)，后端门控） |
| `src/Three.js` | 部分（[根导出表](root-exports.md)，后端门控） |
| `src/animation/AnimationAction.js` | 后续门控 |
| `src/animation/AnimationClip.js` | 后续门控 |
| `src/animation/AnimationMixer.js` | 后续门控 |
| `src/animation/AnimationObjectGroup.js` | 后续门控 |
| `src/animation/AnimationUtils.js` | 后续门控 |
| `src/animation/KeyframeTrack.js` | 后续门控 |
| `src/animation/PropertyBinding.js` | 后续门控 |
| `src/animation/PropertyMixer.js` | 后续门控 |
| `src/animation/tracks/BooleanKeyframeTrack.js` | 后续门控 |
| `src/animation/tracks/ColorKeyframeTrack.js` | 后续门控 |
| `src/animation/tracks/NumberKeyframeTrack.js` | 后续门控 |
| `src/animation/tracks/QuaternionKeyframeTrack.js` | 后续门控 |
| `src/animation/tracks/StringKeyframeTrack.js` | 后续门控 |
| `src/animation/tracks/VectorKeyframeTrack.js` | 后续门控 |
| `src/audio/Audio.js` | 后续门控 / 平台特有未审 |
| `src/audio/AudioAnalyser.js` | 后续门控 / 平台特有未审 |
| `src/audio/AudioContext.js` | 后续门控 / 平台特有未审 |
| `src/audio/AudioListener.js` | 后续门控 / 平台特有未审 |
| `src/audio/PositionalAudio.js` | 后续门控 / 平台特有未审 |
| `src/cameras/ArrayCamera.js` | 部分（见逐符号表） |
| `src/cameras/Camera.js` | 部分（见逐符号表） |
| `src/cameras/CubeCamera.js` | 部分（见逐符号表） |
| `src/cameras/OrthographicCamera.js` | 部分（见逐符号表） |
| `src/cameras/PerspectiveCamera.js` | 部分（见逐符号表） |
| `src/cameras/StereoCamera.js` | 部分（见逐符号表） |
| `src/constants.js` | 未审（[根表列出211直接名字](root-exports.md)，值/typed enum未比对） |
| `src/core/BufferAttribute.js` | 部分（见逐符号表） |
| `src/core/BufferGeometry.js` | 本地专项（指定修订） |
| `src/core/Clock.js` | 部分（见逐符号表） |
| `src/core/EventDispatcher.js` | 部分（见逐符号表） |
| `src/core/GLBufferAttribute.js` | 后续门控（GPU buffer） |
| `src/core/InstancedBufferAttribute.js` | 部分（见逐符号表） |
| `src/core/InstancedBufferGeometry.js` | 部分（见逐符号表） |
| `src/core/InstancedInterleavedBuffer.js` | 部分（见逐符号表） |
| `src/core/InterleavedBuffer.js` | 部分（见逐符号表） |
| `src/core/InterleavedBufferAttribute.js` | 部分（见逐符号表） |
| `src/core/Layers.js` | 部分（见逐符号表） |
| `src/core/Object3D.js` | 部分（见逐符号表） |
| `src/core/Raycaster.js` | 部分（见逐符号表） |
| `src/core/RenderTarget.js` | 部分（见逐符号表） |
| `src/core/RenderTarget3D.js` | 部分（见逐符号表） |
| `src/core/Timer.js` | 部分（见逐符号表） |
| `src/core/Uniform.js` | 部分（见逐符号表） |
| `src/core/UniformsGroup.js` | 部分（见逐符号表） |
| `src/extras/BackgroundBlurGenerator.js` | 后续门控（非当前静态基础范围） |
| `src/extras/Controls.js` | 后续门控（非当前静态基础范围） |
| `src/extras/CubeMapGenerator.js` | 后续门控（非当前静态基础范围） |
| `src/extras/DataUtils.js` | 部分（[直接符号索引](color-management.md)） |
| `src/extras/Earcut.js` | 本地专项（[边界清单](color-management.md)） |
| `src/extras/ImageUtils.js` | 部分（[直接符号索引](color-management.md)） |
| `src/extras/PMREMGenerator.js` | 本地专项（[边界清单](color-management.md)） |
| `src/extras/ShapeUtils.js` | 部分（[直接符号索引](color-management.md)） |
| `src/extras/TextureUtils.js` | 部分（[直接符号索引](color-management.md)） |
| `src/extras/core/Curve.js` | 本地专项（[直接符号表](curves.md)，Frenet/精度） |
| `src/extras/core/CurvePath.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/core/Interpolations.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/core/Path.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/core/Shape.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/core/ShapePath.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/ArcCurve.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/CatmullRomCurve3.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/CubicBezierCurve.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/CubicBezierCurve3.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/Curves.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/EllipseCurve.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/LineCurve.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/LineCurve3.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/QuadraticBezierCurve.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/QuadraticBezierCurve3.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/curves/SplineCurve.js` | 部分（[直接符号表](curves.md)；原数值/几何本地专项） |
| `src/extras/lib/earcut.js` | 本地专项（[边界清单](color-management.md)） |
| `src/geometries/BoxGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/CapsuleGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/CircleGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/ConeGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/CylinderGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/DodecahedronGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/EdgesGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/ExtrudeGeometry.js` | 部分（[构造/数据表](geometries.md)，历史专项有效轮廓严格对照 10/10） |
| `src/geometries/Geometries.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/IcosahedronGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/LatheGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/OctahedronGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/PlaneGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/PolyhedronGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/RingGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/ShapeGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/SphereGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/TetrahedronGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/TorusGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/geometries/TorusKnotGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/TubeGeometry.js` | 本地专项（[构造/数据表](geometries.md)，指定修订） |
| `src/geometries/WireframeGeometry.js` | 部分（[构造/数据直接符号](geometries.md)；数值/几何本地专项） |
| `src/helpers/ArrowHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/AxesHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/Box3Helper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/BoxHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/CameraHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/DirectionalLightHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/GridHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/HemisphereLightHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/PlaneHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/PointLightHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/PolarGridHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/helpers/SkeletonHelper.js` | 后续门控（[直接符号表](helpers.md)） |
| `src/helpers/SpotLightHelper.js` | 部分（[直接符号表](helpers.md)） |
| `src/lights/AmbientLight.js` | 部分（见逐符号表） |
| `src/lights/DirectionalLight.js` | 部分（见逐符号表） |
| `src/lights/DirectionalLightShadow.js` | 部分（见逐符号表） |
| `src/lights/HemisphereLight.js` | 部分（见逐符号表） |
| `src/lights/Light.js` | 部分（见逐符号表） |
| `src/lights/LightProbe.js` | 部分（见逐符号表） |
| `src/lights/LightShadow.js` | 部分（见逐符号表） |
| `src/lights/PointLight.js` | 部分（见逐符号表） |
| `src/lights/PointLightShadow.js` | 部分（见逐符号表） |
| `src/lights/RectAreaLight.js` | 部分（见逐符号表） |
| `src/lights/SpotLight.js` | 部分（见逐符号表） |
| `src/lights/SpotLightShadow.js` | 部分（见逐符号表） |
| `src/lights/webgpu/IESSpotLight.js` | 未审 |
| `src/lights/webgpu/ProjectorLight.js` | 未审 |
| `src/loaders/AnimationLoader.js` | 未审 |
| `src/loaders/AudioLoader.js` | 未审 |
| `src/loaders/BufferGeometryLoader.js` | 未审 |
| `src/loaders/Cache.js` | 未审 |
| `src/loaders/CompressedTextureLoader.js` | 未审 |
| `src/loaders/CubeTextureLoader.js` | 未审 |
| `src/loaders/DataTextureLoader.js` | 未审 |
| `src/loaders/FileLoader.js` | 未审 |
| `src/loaders/ImageBitmapLoader.js` | 未审 |
| `src/loaders/ImageLoader.js` | 未审 |
| `src/loaders/Loader.js` | 未审 |
| `src/loaders/LoaderUtils.js` | 未审 |
| `src/loaders/LoadingManager.js` | 未审 |
| `src/loaders/MaterialLoader.js` | 未审 |
| `src/loaders/ObjectLoader.js` | 未审 |
| `src/loaders/TextureLoader.js` | 未审 |
| `src/loaders/nodes/NodeLoader.js` | 未审 |
| `src/loaders/nodes/NodeMaterialLoader.js` | 未审 |
| `src/loaders/nodes/NodeObjectLoader.js` | 未审 |
| `src/materials/LineBasicMaterial.js` | 部分（见逐符号表） |
| `src/materials/LineDashedMaterial.js` | 部分（见逐符号表） |
| `src/materials/Material.js` | 部分（见逐符号表） |
| `src/materials/Materials.js` | 未审 |
| `src/materials/MeshBasicMaterial.js` | 部分（见逐符号表） |
| `src/materials/MeshDepthMaterial.js` | 部分（见逐符号表） |
| `src/materials/MeshDistanceMaterial.js` | 部分（见逐符号表） |
| `src/materials/MeshLambertMaterial.js` | 部分（见逐符号表） |
| `src/materials/MeshMatcapMaterial.js` | 部分（见逐符号表） |
| `src/materials/MeshNormalMaterial.js` | 部分（见逐符号表） |
| `src/materials/MeshPhongMaterial.js` | 部分（见逐符号表） |
| `src/materials/MeshPhysicalMaterial.js` | 部分（见逐符号表） |
| `src/materials/MeshStandardMaterial.js` | 部分（见逐符号表） |
| `src/materials/MeshToonMaterial.js` | 部分（见逐符号表） |
| `src/materials/PointsMaterial.js` | 部分（见逐符号表） |
| `src/materials/RawShaderMaterial.js` | 部分（见逐符号表） |
| `src/materials/ShaderMaterial.js` | 部分（见逐符号表） |
| `src/materials/ShadowMaterial.js` | 部分（见逐符号表） |
| `src/materials/SpriteMaterial.js` | 部分（见逐符号表） |
| `src/materials/nodes/Line2NodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/LineBasicNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/LineDashedNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/MeshBasicNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/MeshLambertNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/MeshMatcapNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/MeshNormalNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/MeshPhongNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/MeshPhysicalNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/MeshSSSNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/MeshStandardNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/MeshToonNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/NodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/NodeMaterialInstance.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/NodeMaterials.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/PointsNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/ShadowNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/SpriteNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/VolumeNodeMaterial.js` | 后续门控 / 平台特有未审 |
| `src/materials/nodes/manager/NodeMaterialObserver.js` | 后续门控 / 平台特有未审 |
| `src/math/Box2.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Box3.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Color.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/ColorManagement.js` | 部分（[直接符号索引](color-management.md)） |
| `src/math/Cylindrical.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Euler.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Frustum.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/FrustumArray.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Interpolant.js` | 后续门控（非当前静态基础范围） |
| `src/math/Line3.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/MathUtils.js` | 部分（见 [MathUtils 逐符号表](math-utils.md)） |
| `src/math/Matrix2.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Matrix3.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Matrix4.js` | 本地专项（指定修订） |
| `src/math/Plane.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Quaternion.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Ray.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Sphere.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Spherical.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/SphericalHarmonics3.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Triangle.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Vector2.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Vector3.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/Vector4.js` | 部分（[直接符号索引](math-classes.md)；间接/数值语义待验） |
| `src/math/interpolants/BezierInterpolant.js` | 后续门控（非当前静态基础范围） |
| `src/math/interpolants/CubicInterpolant.js` | 后续门控（非当前静态基础范围） |
| `src/math/interpolants/DiscreteInterpolant.js` | 后续门控（非当前静态基础范围） |
| `src/math/interpolants/LinearInterpolant.js` | 后续门控（非当前静态基础范围） |
| `src/math/interpolants/QuaternionLinearInterpolant.js` | 后续门控（非当前静态基础范围） |
| `src/nodes/Nodes.js` | 后续门控 / 平台特有未审 |
| `src/nodes/TSL.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/AccessorsUtils.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Arrays.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Batch.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Bitangent.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/BufferAttributeNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/BufferNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/BuiltinNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Camera.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/ClippingNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/CubeTextureNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Instance.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/LODTransition.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Lights.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/MaterialNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/MaterialProperties.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/MaterialReferenceNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/ModelNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/ModelViewProjectionNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Morph.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Normal.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Object3DNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/PointUVNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Position.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/ReferenceAttributeNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/ReferenceBaseNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/ReferenceNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/ReflectVector.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/RendererReferenceNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/SceneProperties.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Skinning.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/StorageBufferNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/StorageStructNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/StorageTexture3DNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/StorageTextureNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Tangent.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/TangentUtils.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/Texture3DNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/TextureBicubic.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/TextureNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/TextureSizeNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/UV.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/UniformArrayNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/UserDataNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/VelocityNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/accessors/VertexColorNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/code/CodeNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/code/ExpressionNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/code/FunctionCallNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/code/FunctionNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/ArrayNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/AssignNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/AttributeNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/BypassNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/ConstNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/ContextNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/DeferredNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/IndexNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/InputNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/InspectorNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/IsolateNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/LightingModel.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/MRTNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/Node.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeAttribute.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeBuilder.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeCache.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeCode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeError.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeFrame.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeFunction.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeFunctionInput.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeParser.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeUniform.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeUtils.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeVar.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/NodeVarying.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/OutputStructNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/OverrideContextNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/ParameterNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/PropertyNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/StackNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/StackTrace.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/StructNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/StructType.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/StructTypeNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/SubBuildNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/TempNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/UniformGroupNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/UniformNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/VarNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/VaryingNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/core/constants.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/BlendModes.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/BumpMapNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ColorAdjustment.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ColorSpaceFunctions.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ColorSpaceNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/DitherFunctions.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/FrontFacingNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/NormalMapNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/PassNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/PremultiplyAlphaFunctions.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/RenderOutputNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ScreenNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ToneMappingFunctions.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ToneMappingNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ToonOutlinePassNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ViewportDepthNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ViewportDepthTextureNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ViewportSharedTextureNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/display/ViewportTextureNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/fog/Fog.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/BRDF_EON.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/BRDF_GGX.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/BRDF_Lambert.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/BRDF_Sheen.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/DFGLUT.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/D_GGX.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/D_GGX_Anisotropic.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/EnvironmentBRDF.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/F_Schlick.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/LTC.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/Schlick_to_F0.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/V_GGX_SmithCorrelated.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BSDF/V_GGX_SmithCorrelated_Anisotropic.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/BasicLightingModel.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/PhongLightingModel.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/PhysicalLightingModel.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/ShadowMaskModel.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/ToonLightingModel.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/VolumetricLightingModel.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/material/applyIndirectCoverage.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/material/getAlphaHashThreshold.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/material/getGeometryRoughness.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/material/getParallaxCorrectNormal.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/material/getRoughness.js` | 后续门控 / 平台特有未审 |
| `src/nodes/functions/material/getShIrradianceAt.js` | 后续门控 / 平台特有未审 |
| `src/nodes/geometry/RangeNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/gpgpu/AtomicFunctionNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/gpgpu/BarrierNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/gpgpu/ComputeBuiltinNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/gpgpu/ComputeNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/gpgpu/SubgroupFunctionNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/gpgpu/WorkgroupInfoNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/AONode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/AmbientLightNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/AnalyticLightNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/BasicEnvironmentNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/BasicLightMapNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/DirectionalLightNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/EnvironmentNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/HemisphereLightNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/IESSpotLightNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/IrradianceNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/LightProbeNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/LightUtils.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/LightingContextNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/LightingNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/LightsNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/PointLightNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/PointShadowNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/ProjectorLightNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/RectAreaLightNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/ShadowBaseNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/ShadowFilterNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/ShadowNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/lighting/SpotLightNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/materialx/DISCLAIMER.md` | 后续门控 / 平台特有未审 |
| `src/nodes/materialx/MaterialXColor.js` | 后续门控 / 平台特有未审 |
| `src/nodes/materialx/MaterialXColorTransform.js` | 后续门控 / 平台特有未审 |
| `src/nodes/materialx/MaterialXCore.js` | 后续门控 / 平台特有未审 |
| `src/nodes/materialx/MaterialXNodes.js` | 后续门控 / 平台特有未审 |
| `src/nodes/materialx/MaterialXNoise.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/BitcastNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/BitcountNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/ConditionalNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/Hash.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/MathNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/MathUtils.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/OperatorNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/PackFloatNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/Packed4x8IntegerNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/TriNoise3D.js` | 后续门控 / 平台特有未审 |
| `src/nodes/math/UnpackFloatNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/parsers/GLSLNodeFunction.js` | 后续门控 / 平台特有未审 |
| `src/nodes/parsers/GLSLNodeParser.js` | 后续门控 / 平台特有未审 |
| `src/nodes/pmrem/PMREMNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/pmrem/PMREMUtils.js` | 后续门控 / 平台特有未审 |
| `src/nodes/procedural/Checker.js` | 后续门控 / 平台特有未审 |
| `src/nodes/shapes/Shapes.js` | 后续门控 / 平台特有未审 |
| `src/nodes/tsl/TSLBase.js` | 后续门控 / 平台特有未审 |
| `src/nodes/tsl/TSLCore.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/ArrayElementNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/BackgroundBlurNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/ConvertNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/CubeMapNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/CubeTextureBicubic.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/DebugNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/Discard.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/EquirectUV.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/EventNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/FlipNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/FunctionOverloadingNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/JoinNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/LoopNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/MatcapUV.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/MaxMipLevelNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/MemberNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/Oscillators.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/Packing.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/PostProcessingUtils.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/RTTNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/ReflectorNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/Remap.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/RotateNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/SampleNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/SetNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/SplitNode.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/SpriteSheetUV.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/SpriteUtils.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/Timer.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/TriplanarTextures.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/UVUtils.js` | 后续门控 / 平台特有未审 |
| `src/nodes/utils/ViewportUtils.js` | 后续门控 / 平台特有未审 |
| `src/objects/BatchedMesh.js` | 部分（见逐符号表） |
| `src/objects/Bone.js` | 后续门控 |
| `src/objects/ClippingGroup.js` | 部分（见逐符号表） |
| `src/objects/Group.js` | 部分（见逐符号表） |
| `src/objects/InstancedMesh.js` | 部分（见逐符号表） |
| `src/objects/LOD.js` | 部分（见逐符号表） |
| `src/objects/Line.js` | 部分（见逐符号表） |
| `src/objects/LineLoop.js` | 部分（见逐符号表） |
| `src/objects/LineSegments.js` | 部分（见逐符号表） |
| `src/objects/Mesh.js` | 部分（见逐符号表） |
| `src/objects/Points.js` | 部分（见逐符号表） |
| `src/objects/Skeleton.js` | 后续门控 |
| `src/objects/SkinnedMesh.js` | 后续门控 |
| `src/objects/Sprite.js` | 部分（见逐符号表） |
| `src/renderers/WebGL3DRenderTarget.js` | 后续门控 / 平台特有未审 |
| `src/renderers/WebGLArrayRenderTarget.js` | 后续门控 / 平台特有未审 |
| `src/renderers/WebGLCubeRenderTarget.js` | 后续门控 / 平台特有未审 |
| `src/renderers/WebGLRenderTarget.js` | 后续门控 / 平台特有未审 |
| `src/renderers/WebGLRenderer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Animation.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Attributes.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Backend.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Background.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/BindGroup.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Binding.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Bindings.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/BlendMode.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Buffer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/BufferUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/BundleGroup.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/CanvasTarget.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/ChainMap.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/ClippingContext.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Color4.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/ComputePipeline.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Constants.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/CubeRenderTarget.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/DataMap.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/DirectRenderPipeline.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/GPUTimer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Geometries.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/IndirectStorageBufferAttribute.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Info.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/InspectorBase.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Lighting.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Pipeline.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Pipelines.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/PostProcessing.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/ProgrammableStage.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/QuadMesh.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/ReadbackBuffer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderBundle.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderBundles.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderContext.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderContexts.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderList.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderLists.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderObject.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderObjectPipeline.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderObjects.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RenderPipeline.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Renderer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/RendererUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/SampledTexture.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Sampler.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/StandardDrawingPipeline.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Storage3DTexture.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/StorageArrayTexture.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/StorageBuffer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/StorageBufferAttribute.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/StorageInstancedBufferAttribute.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/StorageTexture.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Textures.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/TimestampQueryPool.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/Uniform.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/UniformBuffer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/UniformsGroup.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/XRManager.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/XRRenderTarget.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/extras/BackgroundBlurGenerator.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/extras/CubeMapGenerator.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/extras/PMREMGenerator.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/nodes/NodeBuilderState.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/nodes/NodeLibrary.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/nodes/NodeManager.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/nodes/NodeSampledTexture.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/nodes/NodeSampler.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/nodes/NodeStorageBuffer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/nodes/NodeUniform.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/nodes/NodeUniformBuffer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/common/nodes/NodeUniformsGroup.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/DFGLUTData.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/alphahash_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/alphahash_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/alphamap_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/alphamap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/alphatest_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/alphatest_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/aomap_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/aomap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/batching_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/batching_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/begin_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/beginnormal_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/bsdfs.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/bumpmap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/clearcoat_normal_fragment_begin.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/clearcoat_normal_fragment_maps.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/clearcoat_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/clipping_planes_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/clipping_planes_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/clipping_planes_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/clipping_planes_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/color_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/color_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/color_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/color_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/colorspace_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/colorspace_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/common.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/default_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/default_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/defaultnormal_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/displacementmap_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/displacementmap_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/dithering_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/dithering_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/emissivemap_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/emissivemap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/envmap_common_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/envmap_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/envmap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/envmap_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/envmap_physical_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/envmap_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/fog_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/fog_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/fog_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/fog_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/gradientmap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/iridescence_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/iridescence_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lightmap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lightprobes_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_fragment_begin.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_fragment_end.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_fragment_maps.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_lambert_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_lambert_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_pars_begin.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_phong_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_phong_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_physical_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_physical_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_toon_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/lights_toon_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/logdepthbuf_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/logdepthbuf_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/logdepthbuf_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/logdepthbuf_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/map_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/map_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/map_particle_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/map_particle_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/metalnessmap_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/metalnessmap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/morphcolor_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/morphinstance_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/morphnormal_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/morphtarget_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/morphtarget_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/normal_fragment_begin.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/normal_fragment_maps.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/normal_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/normal_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/normal_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/normalmap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/opaque_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/packing.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/premultiplied_alpha_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/project_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/roughnessmap_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/roughnessmap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/shadowmap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/shadowmap_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/shadowmap_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/shadowmask_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/skinbase_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/skinning_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/skinning_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/skinnormal_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/specularmap_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/specularmap_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/tonemapping_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/tonemapping_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/transmission_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/transmission_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/uv_pars_fragment.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/uv_pars_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/uv_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderChunk/worldpos_vertex.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/background.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/backgroundCube.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/cube.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/depth.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/distance.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/equirect.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/linedashed.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/meshbasic.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/meshlambert.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/meshmatcap.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/meshnormal.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/meshphong.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/meshphysical.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/meshtoon.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/points.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/shadow.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/sprite.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/ShaderLib/vsm.glsl.js` | 后续门控 / 平台特有未审 |
| `src/renderers/shaders/UniformsLib.js` | 部分（[静态16组](uniforms-lib.md)，实际绑定门控） |
| `src/renderers/shaders/UniformsUtils.js` | 部分（见 [UniformsUtils 逐符号表](uniforms.md)） |
| `src/renderers/webgl-fallback/WebGLBackend.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/WebGLBufferRenderer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/nodes/GLSLNodeBuilder.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/utils/WebGLAttributeUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/utils/WebGLCapabilities.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/utils/WebGLConstants.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/utils/WebGLExtensions.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/utils/WebGLState.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/utils/WebGLTextureUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/utils/WebGLTimestampQueryPool.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/utils/WebGLUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl-fallback/utils/WebGLVertexArrayUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLAnimation.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLAttributes.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLBackground.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLBindingStates.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLBufferRenderer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLCapabilities.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLClipping.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLEnvironments.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLExtensions.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLGeometries.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLIndexedBufferRenderer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLInfo.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLLights.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLMaterials.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLMorphtargets.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLObjects.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLOutput.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLProgram.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLPrograms.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLProperties.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLRenderLists.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLRenderStates.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLShader.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLShaderCache.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLShadowMap.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLState.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLTextures.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLUniforms.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLUniformsGroups.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgl/WebGLUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/WebGPUBackend.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/WebGPURenderer.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUBindGroupDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUBufferDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUCommandEncoderDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUComputePassDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUComputePipelineDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUCopyExternalImageDestInfo.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUCopyExternalImageSourceInfo.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUExtent3D.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUPipelineLayoutDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUQuerySetDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPURenderBundleEncoderDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPURenderPassColorAttachment.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPURenderPassDepthStencilAttachment.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPURenderPassDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPURenderPassTimestampWrites.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPURenderPipelineDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUSamplerDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUShaderModuleDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUTexelCopyBufferInfo.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUTexelCopyBufferLayout.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUTexelCopyTextureInfo.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUTextureDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/descriptors/GPUTextureViewDescriptor.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/nodes/BasicNodeLibrary.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/nodes/StandardNodeLibrary.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/nodes/WGSLNodeBuilder.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/nodes/WGSLNodeFunction.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/nodes/WGSLNodeParser.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/utils/WebGPUAttributeUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/utils/WebGPUBindingUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/utils/WebGPUCapabilities.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/utils/WebGPUConstants.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/utils/WebGPUPipelineUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/utils/WebGPUTexturePassUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/utils/WebGPUTextureUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/utils/WebGPUTimestampQueryPool.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webgpu/utils/WebGPUUtils.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webxr/WebXRController.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webxr/WebXRDepthSensing.js` | 后续门控 / 平台特有未审 |
| `src/renderers/webxr/WebXRManager.js` | 后续门控 / 平台特有未审 |
| `src/scenes/Fog.js` | 部分（见逐符号表） |
| `src/scenes/FogExp2.js` | 部分（见逐符号表） |
| `src/scenes/Scene.js` | 部分（见逐符号表） |
| `src/textures/CanvasTexture.js` | 未审 |
| `src/textures/CompressedArrayTexture.js` | 未审 |
| `src/textures/CompressedCubeTexture.js` | 未审 |
| `src/textures/CompressedTexture.js` | 未审 |
| `src/textures/CubeDepthTexture.js` | 未审 |
| `src/textures/CubeTexture.js` | 未审 |
| `src/textures/Data3DTexture.js` | 未审 |
| `src/textures/DataArrayTexture.js` | 未审 |
| `src/textures/DataTexture.js` | 未审 |
| `src/textures/DepthTexture.js` | 未审 |
| `src/textures/ExternalTexture.js` | 未审 |
| `src/textures/FramebufferTexture.js` | 未审 |
| `src/textures/HTMLTexture.js` | 未审 |
| `src/textures/Texture.js` | 未审 |
| `src/textures/TextureSource.js` | 未审 |
| `src/textures/VideoFrameTexture.js` | 未审 |
| `src/textures/VideoTexture.js` | 未审 |
| `src/utils.js` | 未审 |
