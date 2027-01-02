# Ordinary addon directory audit

Actual pinned tree ef8cc6431ec0caea30aa9326dcf5d55d83f77391 for selected 9 addon directories. File-level scope only, not total addon compatibility, not all source implementations. Static source interfaces/known native mappings are distinguished from deferred algorithms and gated renderer/platform files. Loader/exporter source inventory maintained separately in [R188_ASSET_DIRECT_INVENTORY.md](../../R188_ASSET_DIRECT_INVENTORY.md).

Actual selected files: 117. Scope includes only geometries, helpers, lighting, lights, lines, math, misc, objects, utils.

**2027-01-03 02:33 JST handoff:** Tyler assigned addon noise/math, geometries and modifiers gap implementation to a separate Claude cloud branch. The rows for these directories below capture already-audited history only; do not launch duplicate new implementation here. Claude maintains its own docs/r188/claude-addons.md on its separate branch. Existing user-local #186 geometry/precision work remains local. The five actual modifier source files are separately handed off: CurveModifier.js, CurveModifierGPU.js (GPU gated), EdgeSplitModifier.js, SimplifyModifier.js, TessellateModifier.js. This inventory does not classify their new branch results.

## geometries

| Pinned actual file | Audited contract / native boundary | Status |
|---|---|---|
| [geometries/BoxLineGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/BoxLineGeometry.js) | BoxLineGeometry; src/addon_utils.rs / [basic-addons](basic-addons.md) | 部分 |
| [geometries/ConvexGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/ConvexGeometry.js) | ConvexGeometry; src/hull.rs / bounded native hull; exact topology local | 部分 |
| [geometries/DecalGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/DecalGeometry.js) | DecalGeometry; src/decal.rs / native checked projection; local exact topology | 部分 |
| [geometries/LoftGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/LoftGeometry.js) | LoftGeometry(sections,options); Complex profile correspondence/geometry; no named native found; local topology | 本地专项 |
| [geometries/ParametricFunctions.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/ParametricFunctions.js) | klein, plane, mobius, mobius3d; src/parametric.rs ParametricFunctions all four; independent numerical expression | 部分 |
| [geometries/ParametricGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/ParametricGeometry.js) | ParametricGeometry; src/parametric.rs generic function/derivative/normal sampling | 部分 |
| [geometries/RoundedBoxGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/RoundedBoxGeometry.js) | RoundedBoxGeometry; src/primitives.rs existing constructor; UV/cardinality local | 部分 |
| [geometries/TeapotGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/TeapotGeometry.js) | TeapotGeometry(size,segments,bottom,lid,body,fitLid,blinn); Bicubic patch/source topology; no named native found; local geometry | 本地专项 |
| [geometries/TextGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/geometries/TextGeometry.js) | TextGeometry; src/font.rs TextGeometry, asset/font subset; shaping and exact outlines not all covered | 部分 |

## helpers

| Pinned actual file | Audited contract / native boundary | Status |
|---|---|---|
| [helpers/AnimationPathHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/AnimationPathHelper.js) | #184 animation | 后续门控 |
| [helpers/LightProbeGridHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/LightProbeGridHelper.js) | #185 GPU grid visualization | 后续门控 |
| [helpers/LightProbeGridHelperWebGL.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/LightProbeGridHelperWebGL.js) | #185 GPU grid visualization | 后续门控 |
| [helpers/LightProbeHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/LightProbeHelper.js) | r188 deprecated no render; runtime helper gated | 后续门控 |
| [helpers/LightProbeHelperGPU.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/LightProbeHelperGPU.js) | #185 renderer | 后续门控 |
| [helpers/OctreeHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/OctreeHelper.js) | OctreeHelper; src/debug_helpers.rs / [debug helpers](debug-helpers.md) | 部分 |
| [helpers/PositionalAudioHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/PositionalAudioHelper.js) | Host/audio renderer; metadata only | 后续门控 |
| [helpers/RapierHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/RapierHelper.js) | Physics visualization / external integration | 后续门控 |
| [helpers/RectAreaLightHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/RectAreaLightHelper.js) | RectAreaLightHelper; src/debug_helpers.rs / [debug helpers](debug-helpers.md) | 部分 |
| [helpers/TextureHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/TextureHelper.js) | Texture renderer preview | 后续门控 |
| [helpers/TextureHelperGPU.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/TextureHelperGPU.js) | GPU texture preview | 后续门控 |
| [helpers/VertexNormalsHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/VertexNormalsHelper.js) | VertexNormalsHelper::update; src/helpers.rs new/update authored snapshots | 部分 |
| [helpers/VertexTangentsHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/VertexTangentsHelper.js) | VertexTangentsHelper::update; src/helpers.rs new/update authored snapshots | 部分 |
| [helpers/ViewHelper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/helpers/ViewHelper.js) | Viewport controls/renderer host | 后续门控 |

## lighting

| Pinned actual file | Audited contract / native boundary | Status |
|---|---|---|
| [lighting/ClusteredLighting.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/ClusteredLighting.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lighting/DynamicLighting.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/DynamicLighting.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lighting/LightMapper.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/LightMapper.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lighting/LightProbeGrid.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/LightProbeGrid.js) | LightProbeGrid dimensions/probePosition/bake; [authored static SH grid](light-probe-grid.md); no bake | 部分 |
| [lighting/LightProbeGridUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/LightProbeGridUtils.js) | Temporary render/bake SunLight substitution; no live scene mutation | 后续门控 |
| [lighting/LightProbeGridVoxelBaker.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/LightProbeGridVoxelBaker.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lighting/LightProbeGridWebGL.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/LightProbeGridWebGL.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lighting/RayTracedRadiosity.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/RayTracedRadiosity.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lighting/vxgi/VXGIConeTracer.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/vxgi/VXGIConeTracer.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lighting/vxgi/VXGINode.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/vxgi/VXGINode.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lighting/vxgi/VXGISceneCollector.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/vxgi/VXGISceneCollector.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lighting/vxgi/VXGIVolume.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lighting/vxgi/VXGIVolume.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |

## lights

| Pinned actual file | Audited contract / native boundary | Status |
|---|---|---|
| [lights/LightProbeGenerator.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lights/LightProbeGenerator.js) | Deprecated r188 helper; src/environment_sh.rs native project_environment_sh; not r188 deprecated no-op | 部分 |
| [lights/RectAreaLightTexturesLib.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lights/RectAreaLightTexturesLib.js) | LTC GPU/texture data for renderer | 后续门控 |
| [lights/RectAreaLightUniformsLib.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lights/RectAreaLightUniformsLib.js) | LTC renderer uniform data | 后续门控 |
| [lights/SunLight.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lights/SunLight.js) | SunLight constructor/copy/toJSON; [cascade data only](sun-shadow-layout.md); runtime light absent | 部分 |
| [lights/SunLightNode.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lights/SunLightNode.js) | #185 light shader node | 后续门控 |
| [lights/SunLightShadow.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lights/SunLightShadow.js) | SunLightShadow updateMatrices; [static split/tile/fade layout](sun-shadow-layout.md); fit/render local | 部分 |
| [lights/SunShadowNode.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lights/SunShadowNode.js) | #185 shadow shader node | 后续门控 |

## lines

| Pinned actual file | Audited contract / native boundary | Status |
|---|---|---|
| [lines/Line2.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/Line2.js) | Wide-line renderer object | 后续门控 |
| [lines/LineGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/LineGeometry.js) | setPositions/setColors/setFromPoints/fromLine; [WideLineGeometry](wide-lines.md), explicit native distinct from ordinary LineGeometry | 部分 |
| [lines/LineMaterial.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/LineMaterial.js) | Wide-line shader material; static endpoint data only | 后续门控 |
| [lines/LineSegments2.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/LineSegments2.js) | computeLineDistances; [wide line cumulative distance data](wide-lines.md); object/renderer absent | 部分 |
| [lines/LineSegmentsGeometry.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/LineSegmentsGeometry.js) | constructor/setPositions/setColors/bounds; [WideLineSegmentsGeometry](wide-lines.md) static endpoint template/attributes | 部分 |
| [lines/Wireframe.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/Wireframe.js) | Wide-line renderer object | 后续门控 |
| [lines/WireframeGeometry2.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/WireframeGeometry2.js) | constructor; [WireframeGeometry2](wide-lines.md) native static wireframe pairs | 部分 |
| [lines/webgpu/Line2.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/webgpu/Line2.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lines/webgpu/LineSegments2.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/webgpu/LineSegments2.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |
| [lines/webgpu/Wireframe.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/lines/webgpu/Wireframe.js) | Renderer-specific family identified from source tree; internal implementation intentionally unreviewed | 后续门控 |

## math

| Pinned actual file | Audited contract / native boundary | Status |
|---|---|---|
| [math/Capsule.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/Capsule.js) | set/copy/intersectsBox/getCenter/translate; [native spatial addon](spatial-addons.md) | 部分 |
| [math/ColorConverter.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/ColorConverter.js) | HSV converter; src/color_addons.rs ColorConverter set_hsv/get_hsv | 部分 |
| [math/ColorSpaces.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/ColorSpaces.js) | DisplayP3 / LinearDisplayP3 / LinearRec2020 definitions; [static P3 metadata](color-management.md); Rec2020/dynamic registry not implemented | 部分 |
| [math/ConvexHull.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/ConvexHull.js) | setFromPoints/setFromObject/contains/intersect; [native spatial addon](spatial-addons.md); mutable graph exports missing | 部分 |
| [math/Halton.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/Halton.js) | Halton sampling; src/addon_utils.rs / [basic-addons](basic-addons.md) | 部分 |
| [math/ImprovedNoise.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/ImprovedNoise.js) | noise; src/noise.rs ImprovedNoise native checked seed/table | 部分 |
| [math/Lut.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/Lut.js) | Lut sample/range/map; src/color_addons.rs native color map; DOM canvas not implemented | 部分 |
| [math/MeshSurfaceSampler.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/MeshSurfaceSampler.js) | setWeightAttribute/build/sample; [native spatial addon](spatial-addons.md) typed sample/explicit RNG | 部分 |
| [math/OBB.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/OBB.js) | set/contains/overlap/intersects/ray/transform; [native spatial addon](spatial-addons.md) | 部分 |
| [math/Octree.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/Octree.js) | build/queries/overlap/ray; [native spatial addon](spatial-addons.md); penetration vectors not implemented | 部分 |
| [math/SimplexNoise.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/math/SimplexNoise.js) | noise/noise3d/noise4d; src/noise.rs SimplexNoise checked native table | 部分 |

## misc

| Pinned actual file | Audited contract / native boundary | Status |
|---|---|---|
| [misc/ConvexObjectBreaker.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/ConvexObjectBreaker.js) | prepareBreakableObject/subdivideByImpact/cutByPlane; Contact/splitting/fragment state; local Boolean/topology | 本地专项 |
| [misc/GPUComputationRenderer.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/GPUComputationRenderer.js) | GPU compute | 后续门控 |
| [misc/Gyroscope.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/Gyroscope.js) | updateMatrixWorld; [static parent/world transform](gyroscope.md), no live subclass | 部分 |
| [misc/LoadingScreen.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/LoadingScreen.js) | Host/DOM presentation | 后续门控 |
| [misc/MD2Character.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/MD2Character.js) | #184 animation | 后续门控 |
| [misc/MD2CharacterComplex.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/MD2CharacterComplex.js) | #184 animation | 后续门控 |
| [misc/MorphAnimMesh.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/MorphAnimMesh.js) | #184 morph animation | 后续门控 |
| [misc/MorphBlendMesh.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/MorphBlendMesh.js) | #184 morph mixer | 后续门控 |
| [misc/ProgressiveLightMapGPU.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/ProgressiveLightMapGPU.js) | #185 bake renderer | 后续门控 |
| [misc/RollerCoaster.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/RollerCoaster.js) | RollerCoasterGeometry/Lifters/Shadow/Sky/Trees; Complex curve-driven procedural shapes; individual native exact names not found; local visual geometry | 本地专项 |
| [misc/Sculptor.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/Sculptor.js) | Actual source tree path only; no implementation/absence claim | 未审 |
| [misc/SculptorMesh.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/SculptorMesh.js) | Actual source tree path only; no implementation/absence claim | 未审 |
| [misc/SculptorTools.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/SculptorTools.js) | Actual source tree path only; no implementation/absence claim | 未审 |
| [misc/SculptorUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/SculptorUtils.js) | getMemory/element helpers/ray-triangle/distance helpers declarations inspected; implementation coverage not audited | 未审 |
| [misc/TileCreasedNormalsPlugin.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/TileCreasedNormalsPlugin.js) | processTileModel/computeCreasedNormals; Native to_creased_normals exists but plugin scene mutation/snapping local | 本地专项 |
| [misc/TubePainter.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/TubePainter.js) | TubePainter constructor, stroke and round caps; Dynamic cap/vertex update geometry; native TubeGeometry different; local algorithm | 本地专项 |
| [misc/Volume.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/Volume.js) | access/reverseAccess/map/computeMinMax/extractSlice; [typed Volume scalar data](volume.md), native-axis only | 部分 |
| [misc/VolumeSlice.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/misc/VolumeSlice.js) | constructor/repaint/updateGeometry/sliceAccess; [borrowed identity-axis slice](volume.md); no Canvas/RAS render | 部分 |

## objects

| Pinned actual file | Audited contract / native boundary | Status |
|---|---|---|
| [objects/GaussianSplat.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/GaussianSplat.js) | #185 strict splat renderer gate | 后续门控 |
| [objects/GroundedSkybox.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/GroundedSkybox.js) | GroundedSkybox(map,height,radius,resolution); Specific environment geometry; local visual/PMREM | 本地专项 |
| [objects/Impostor.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/Impostor.js) | impostor object / layout; [static view atlas data](impostor-atlas.md); renderer object absent | 部分 |
| [objects/Lensflare.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/Lensflare.js) | #185 photometric renderer visual | 后续门控 |
| [objects/LensflareMesh.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/LensflareMesh.js) | #185 renderer visual | 后续门控 |
| [objects/MarchingCubes.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/MarchingCubes.js) | init/addBall/addPlane/setCell/blur/reset/update; Native SDF marching tetrahedra is distinct; exact field/polygon tables/topology local | 本地专项 |
| [objects/Reflector.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/Reflector.js) | #185 scene reflection renderer | 后续门控 |
| [objects/ShadowMesh.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/ShadowMesh.js) | update; [static homogeneous projection](shadow-mesh.md); actual mesh/stencil absent | 部分 |
| [objects/Sky.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/Sky.js) | #185 visual shader | 后续门控 |
| [objects/SkyMesh.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/SkyMesh.js) | #185 visual shader | 后续门控 |
| [objects/Water.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/Water.js) | #185 shader/renderer | 后续门控 |
| [objects/Water2Mesh.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/Water2Mesh.js) | #185 shader/renderer | 后续门控 |
| [objects/WaterMesh.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/objects/WaterMesh.js) | #185 shader/renderer | 后续门控 |

## utils

| Pinned actual file | Audited contract / native boundary | Status |
|---|---|---|
| [utils/BufferGeometryUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/BufferGeometryUtils.js) | 13 exact exports (see appendix); src/geometry_utils.rs; all native routes, not JS behavior | 部分 |
| [utils/CameraUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/CameraUtils.js) | off-axis projection utility; [camera-utils](camera-utils.md) | 部分 |
| [utils/ColorUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/ColorUtils.js) | setKelvin; src/color_addons.rs / [spatial-addons](spatial-addons.md) | 部分 |
| [utils/GaussianSplatUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/GaussianSplatUtils.js) | #185 strict splat gate; do not implement packed data in current scope | 后续门控 |
| [utils/GeometryCompressionUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/GeometryCompressionUtils.js) | geometry compression encoders; [geometry-compression](geometry-compression.md) native static | 部分 |
| [utils/GeometryUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/GeometryUtils.js) | hilbert2D/hilbert3D/gosper; [procedural paths](procedural-paths.md) | 部分 |
| [utils/GutterFillGenerator.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/GutterFillGenerator.js) | generate(source,renderTarget) renderer; observed source declaration | 后续门控 |
| [utils/ImpostorAtlas.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/ImpostorAtlas.js) | constructor/view layout/bake; [static view atlas data](impostor-atlas.md); bake gated | 部分 |
| [utils/LDrawUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/LDrawUtils.js) | Asset LDraw utilities; Asset specialist; no matching local native loader promised | 本地专项 |
| [utils/MeshletGeometryUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/MeshletGeometryUtils.js) | createMeshlets/hierarchy; Meshopt cluster/simplifier dependency, hierarchy/topology local | 本地专项 |
| [utils/Reprojection.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/Reprojection.js) | historyUV/depth/update(renderer), #185 | 后续门控 |
| [utils/SceneOptimizer.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/SceneOptimizer.js) | removeEmptyNodes/toBatchedMesh/toInstancingMesh; [conservative author scene cleanup](scene-optimizer.md); auto batching local | 部分 |
| [utils/SceneUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/SceneUtils.js) | static scene traversal/instance utilities; [scene-utils](scene-utils.md) | 部分 |
| [utils/SeamStitchGenerator.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/SeamStitchGenerator.js) | setGeometry/generate renderer; source declaration checked | 后续门控 |
| [utils/ShadowMapViewer.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/ShadowMapViewer.js) | #185 GPU preview | 后续门控 |
| [utils/ShadowMapViewerGPU.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/ShadowMapViewerGPU.js) | #185 GPU preview | 后续门控 |
| [utils/SkeletonUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/SkeletonUtils.js) | #184 skin/skeleton | 后续门控 |
| [utils/SortUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/SortUtils.js) | radix sort; [basic-addons](basic-addons.md) | 部分 |
| [utils/UVsDebug.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/UVsDebug.js) | UVsDebug; [typed contours/labels](uv-debug.md), no Canvas | 部分 |
| [utils/WebGLTextureUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/WebGLTextureUtils.js) | #185 backend texture operations | 后续门控 |
| [utils/WebGPUTextureUtils.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/WebGPUTextureUtils.js) | #185 backend texture operations | 后续门控 |
| [utils/WorkerPool.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/WorkerPool.js) | Platform worker runtime not in ordinary static scope | 后续门控 |
| [utils/unwrapUVs.js](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/utils/unwrapUVs.js) | unwrapUVs(root,options); Chart growth/LSCM/packing; exact UV local | 本地专项 |

## BufferGeometryUtils actual exports

| r188 export | src/geometry_utils.rs mapping | Status |
|---|---|---|
| computeMikkTSpaceTangents | compute_mikk_tspace_tangents / compute_mikk_triangle_tangents; independent native tangent solver, exact reference not asserted | 部分 |
| mergeGeometries | merge_geometries | 部分 |
| mergeAttributes | merge_attributes | 部分 |
| deepCloneAttribute | deep_clone_attribute | 部分 |
| deinterleaveAttribute | deinterleave_attribute | 部分 |
| deinterleaveGeometry | deinterleave_geometry | 部分 |
| interleaveAttributes | interleave_attributes | 部分 |
| estimateBytesUsed | estimate_bytes_used | 部分 |
| mergeVertices | merge_vertices; checked tolerance | 部分 |
| remapAttribute | remap_attribute | 部分 |
| toTrianglesDrawMode | to_triangles_draw_mode | 部分 |
| computeMorphedAttributes | compute_morphed_attributes; static bake_morphs, no animation/skin | 部分 |
| mergeGroups | merge_groups | 部分 |
| toCreasedNormals | to_creased_normals; numeric/topology local | 部分 |

## Remaining boundary

States in this selected file inventory: {'部分': 45, '本地专项': 11, '后续门控': 57, '未审': 4}; not a completion percentage. Major uncovered buckets are complex topology/UV/chart/surface algorithms and renderer/GPU/animation/platform-only behavior, plus the explicit unreviewed entries. Existing ordinary native APIs are not reimplemented merely to match another name.
