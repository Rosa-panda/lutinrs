# Three.js r188 Addons.js ordinary visual source export manifest
Pinned official commit ef8cc6431ec0caea30aa9326dcf5d55d83f77391, MIT, Addons.js blob cf185d7c41c77a17861cb8234c958868b0aa08ea. https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/examples/jsm/Addons.js
Entrypoint has 251 reexport directives. 220 ordinary visual/model/asset/local parser/render/tools routes expanded through 220 exact source files (0 failed, no further wildcard routes in admitted leaf files). 317 unique static leaf named symbols, 262 unique top-level admitted Addons public names including namespace facade names and explicit aliases, not coverage percentage. 31 host/platform/device or UI-input adapter paths were not expanded and are listed below; this is not a claim they are implemented or silently removed. Static export parse only; parser method/signature/behavior coverage and actual native implementation are separate. Asset loader names denote local caller-provided byte/path abstraction and documented format, not external network functionality. Physics/codec dependency wrappers listed as names only and need explicit local native dependency/implementation plan, no claim supported. DOM-based renderers and input controls need separately designed native adapters; excluded implementations not studied.
## Native authored addon equivalents or adaptations (partial, source-only)

These rows map actual ordinary native source; additional methods/behavior and local verification remain incomplete. See [API.md](API.md), [THREE_R188.md](THREE_R188.md) and [HANDOFF.md](HANDOFF.md).

| Source family | Native authored paths / limitations |
| --- | --- |
| GLTFLoader / GLTFExporter | glb.rs, import.rs, loaders.rs, exporters.rs: static local GLB/caller buffers, physical materials/morphs/instances; animation/renderer gated. |
| OBJLoader/Exporter, MTLLoader | mesh_text_import.rs, exporters.rs, mtl.rs: authored polygons, labels, ordered mixed f/l/p and caller materials; no external resolution/freeform. |
| STLLoader/Exporter | loaders.rs, mesh_text_import.rs, stl_color.rs: binary/ASCII, Magics/explicit VisCAM colors and explicit Magics export. |
| PLYLoader/Exporter | ply.rs: typed points/tri/quads, custom scalars and per-face UV/RGBA, static world export; large n-gons/list custom unsupported. |
| HDRLoader/RGBELoader, TGALoader, DDSLoader, KTXLoader/KTX2Loader | hdr.rs, tga.rs, dds.rs, bc_decode.rs, ktx.rs: selected decoded texture formats, authored mips and KTX2 Zlib; Basis/Zstd/full GPU formats pending. |
| EXRLoader/Exporter, TIFFLoader | exr.rs, exr_export.rs, tiff.rs: bounded typed scanline/tile subsets and explicit codecs; see detailed format limitations. |
| SVGLoader, PCDLoader, IESLoader, LUTCubeLoader, LUT3dlLoader | svg*.rs, pcd.rs, ies.rs, lut.rs: bounded local ordinary parsing; no host resolution or full conformance. |
| RoundedBox/Convex/Parametric/Decal geometries and ConvexHull | primitives.rs, hull.rs, parametric.rs, decal.rs: static checked authoring implementations. |
| CurveExtras (14 named curves) | curve_extras.rs: actual native formula curves and analytic dual-number tangents, all source defaults; no arbitrary runtime constructor lookup. |
| NURBSCurve/Surface/Volume/Utils | nurbs.rs: f64 B-spline/rational derivatives and tensor products, analytic surface mesh; native domain checks and no exact JSON parity. |
| BufferGeometryUtils | geometry_utils.rs, mikk_triangles.rs: typed mesh utility methods and independent native Mikkelsen triangle grouping, caller solver; not exact C/Bevy equivalence. |
| MeshSurfaceSampler | surface_sampler.rs: area-weighted authored sampling and interpolation. |
| Tessellate/EdgeSplit/Simplify modifiers | modifiers.rs, simplify.rs: native bounded subdivision, sharp fan split, conservative endpoint-QEM. |
| OBB/Capsule/Octree | spatial_shapes.rs, spatial.rs: bounding volumes, broad/narrow static queries, BVH extra; penetration response and dynamics absent. |
| ImprovedNoise/SimplexNoise/ColorConverter/Lut | noise.rs, color_addons.rs: gradient/simplex, HSV and palette; native byte-strip instead of DOM canvas. |
| LightProbeGenerator (deprecated r188 no-op) | environment_sh.rs: actual native radiance projection and rotation, not a fake empty probe. |

The exact leaf names below remain a source inventory; anything not mapped or behaviorally implemented remains pending. Animation/#184, renderer/#185 and host-only adapters stay separately scoped.

## Exact admitted routes, per leaf export names
- examples/jsm/animation/AnimationClipCreator.js @ 806f87ee3de8aaa87ee4ef5a56ead3fb0e855a43 [*]: AnimationClipCreator
- examples/jsm/animation/CCDIKSolver.js @ d35e7f535b8e211bfb8ee97588695c826a82fb48 [*]: CCDIKSolver, CCDIKHelper
- examples/jsm/csm/CSM.js @ 2213f961329f4a5d7d7367c1d0530f02a6b237e0 [*]: CSM
- examples/jsm/csm/CSMFrustum.js @ a4b6f7507589b2bff58c88adba472ab35fb2bf71 [*]: CSMFrustum
- examples/jsm/csm/CSMHelper.js @ d62dfcf8113e8afccbb1a482143c8134dac2b7f3 [*]: CSMHelper
- examples/jsm/csm/CSMShader.js @ c286e52e590cdfdea7fb477d019069e60a736561 [*]: CSMShader
- examples/jsm/curves/CurveExtras.js @ 0073a48c1b3e30a20fe909496e49d73c0724812c [* as Curves]: GrannyKnot, HeartCurve, VivianiCurve, KnotCurve, HelixCurve, TrefoilKnot, TorusKnot, CinquefoilKnot, TrefoilPolynomialKnot, FigureEightPolynomialKnot, DecoratedTorusKnot4a, DecoratedTorusKnot4b, DecoratedTorusKnot5a, DecoratedTorusKnot5c
- examples/jsm/curves/NURBSCurve.js @ 585210e67f84b7e5f78545bf7b26c61e17454839 [*]: NURBSCurve
- examples/jsm/curves/NURBSSurface.js @ 67da9f2bff77174fe077b521586d9df6a11101a1 [*]: NURBSSurface
- examples/jsm/curves/NURBSVolume.js @ 70ed12ba61fc1a47c3887fc8f25591ae8a16e5ef [*]: NURBSVolume
- examples/jsm/curves/NURBSUtils.js @ eaf1a6b66b4796b81cae0fba49ae1bee4c562d9e [* as NURBSUtils]: findSpan, calcBasisFunctions, calcBSplinePoint, calcBasisFunctionDerivatives, calcBSplineDerivatives, calcKoverI, calcRationalCurveDerivatives, calcNURBSDerivatives, calcSurfacePoint, calcVolumePoint
- examples/jsm/effects/AnaglyphEffect.js @ 3882e25519cc5669a8b92671b9c0c10fef624785 [*]: AnaglyphEffect
- examples/jsm/effects/AsciiEffect.js @ db810c21709352a38ee9419ee3e62ca95b8e83c7 [*]: AsciiEffect
- examples/jsm/effects/OutlineEffect.js @ e2fd11417fe433a93c555afc1e051d15a5b4d76e [*]: OutlineEffect
- examples/jsm/effects/ParallaxBarrierEffect.js @ 90573306be731a4f6034c5af1a1b04243a816902 [*]: ParallaxBarrierEffect
- examples/jsm/effects/StereoEffect.js @ e5056f7173e573a74537063302775f1454b18eef [*]: StereoEffect
- examples/jsm/environments/ColorEnvironment.js @ 7e1b78bde6d67d34dbc4f787a6ad66d8cec9d65a [*]: ColorEnvironment
- examples/jsm/environments/DebugEnvironment.js @ a4a85a71015a9cd5116e4f1db8cc9c8e86c0a74c [*]: DebugEnvironment
- examples/jsm/environments/RoomEnvironment.js @ f18392e2505f18d1e39de6d1d6747091edb36c20 [*]: RoomEnvironment
- examples/jsm/exporters/DRACOExporter.js @ f8a2a86e71b252c2174c416ecbe6e26df2f0d795 [*]: DRACOExporter
- examples/jsm/exporters/EXRExporter.js @ 0027a99a2f2a6f41e17efe9f77bdb351fa4c1d52 [*]: EXRExporter, NO_COMPRESSION, RLE_COMPRESSION, ZIP_COMPRESSION, ZIPS_COMPRESSION, PIZ_COMPRESSION
- examples/jsm/exporters/GLTFExporter.js @ 0e39f51964593a4cc9e7a708b52c4a44cc02fc54 [*]: GLTFExporter
- examples/jsm/exporters/KTX2Exporter.js @ f3e72e00ad32e71912f3454522e088bd9c693ebf [*]: KTX2Exporter
- examples/jsm/exporters/OBJExporter.js @ abcdb394e2ab3ca707719a7bc1c7159a80dd41e1 [*]: OBJExporter
- examples/jsm/exporters/PLYExporter.js @ ebf4dcff9d68c46377ff52b8d3b2f421b02df544 [*]: PLYExporter
- examples/jsm/exporters/STLExporter.js @ 7408c96efa650b6cc04e386d36b8c2d3d69fa73e [*]: STLExporter
- examples/jsm/exporters/USDZExporter.js @ a13f2b9fc1371e68386b776dc3daa90b5780c67c [*]: USDZExporter
- examples/jsm/geometries/BoxLineGeometry.js @ c344c4ee765ca4e35e1c49d86de92d2250fe3a77 [*]: BoxLineGeometry
- examples/jsm/geometries/ConvexGeometry.js @ c35db77fdb6929b89d5ad5b249e6d3ad9d439f4f [*]: ConvexGeometry
- examples/jsm/geometries/DecalGeometry.js @ c5d139ff563b001c356ccc40bb5ef74215cec60a [*]: DecalGeometry, DecalVertex
- examples/jsm/geometries/LoftGeometry.js @ f3e0d0d3791f76c30d4e166974d19ad7e477329b [*]: LoftGeometry
- examples/jsm/geometries/ParametricFunctions.js @ 9173fad3c67b405e0811baaa599f949c5648ae1d [*]: klein, plane, mobius, mobius3d
- examples/jsm/geometries/ParametricGeometry.js @ 5aedebc93bfd4c2acd0b69047773f06c4ab03260 [*]: ParametricGeometry
- examples/jsm/geometries/RoundedBoxGeometry.js @ 038370c48e7cbcb6749cbf7121372d8c39020a60 [*]: RoundedBoxGeometry
- examples/jsm/geometries/TeapotGeometry.js @ 2170fcc41ac0449d761a6c21a950c8eb96564696 [*]: TeapotGeometry
- examples/jsm/geometries/TextGeometry.js @ f33d55d09a0de4dd278a60653a62a0806d4e2c55 [*]: TextGeometry
- examples/jsm/helpers/AnimationPathHelper.js @ 4b1ac5b5b62ba3ac439f98a62587ce1c488918c7 [*]: AnimationPathHelper
- examples/jsm/helpers/LightProbeHelper.js @ 3389ebbd6ce80be9a88320e2d598c63cbdec7c29 [*]: LightProbeHelper
- examples/jsm/helpers/OctreeHelper.js @ b622fdd08ddc183a2d37668a27e1ff638b72c0c8 [*]: OctreeHelper
- examples/jsm/helpers/RapierHelper.js @ 34f0d0536b27de6013754784388509348d7bfe8e [*]: RapierHelper
- examples/jsm/helpers/RectAreaLightHelper.js @ 0dc0a15a5b2e74b63e0b8e3af7a70647770df349 [*]: RectAreaLightHelper
- examples/jsm/helpers/TextureHelper.js @ 531448d79588dd1253e503293a8e744377f6114b [*]: TextureHelper
- examples/jsm/helpers/VertexNormalsHelper.js @ bb4b2a25956d2ea3017e70237bac10e9628daba7 [*]: VertexNormalsHelper
- examples/jsm/helpers/VertexTangentsHelper.js @ b919737cadc1ac832fde5d96ae45a3801701f39b [*]: VertexTangentsHelper
- examples/jsm/helpers/ViewHelper.js @ 8c007d7e633291fff9e44973c3d4f0995c55a32e [*]: ViewHelper
- examples/jsm/interactive/SelectionBox.js @ 059482f4fce255a4cd646a891f58995490255990 [*]: SelectionBox
- examples/jsm/lights/LightProbeGenerator.js @ 9d716d68155f09a8e17cc1fc2e451fa28e310d76 [*]: LightProbeGenerator
- examples/jsm/lights/RectAreaLightTexturesLib.js @ 0b717c184c25ac567b43e3cb5cd120278a2cde4a [*]: RectAreaLightTexturesLib
- examples/jsm/lights/RectAreaLightUniformsLib.js @ b9a6a51a6cf3b804747c2d2af5b7b353cb63c8fb [*]: RectAreaLightUniformsLib
- examples/jsm/lines/Line2.js @ 34aeecbcb9eb1abc0736f6b6372993b0126bbdf2 [*]: Line2
- examples/jsm/lines/LineGeometry.js @ 625cd92c8dd947e7a5785a42f0b9bfc4da4b8b5e [*]: LineGeometry
- examples/jsm/lines/LineMaterial.js @ b5e47f8466efabba13f7bdd6f34dac0f84fccb13 [*]: LineMaterial
- examples/jsm/lines/LineSegments2.js @ a5a8f7eef28ce2f59a6c99b99c1304df9e7a9175 [*]: LineSegments2
- examples/jsm/lines/LineSegmentsGeometry.js @ 8186bfaed64342a980e3f7157f2b47bb1bc7a419 [*]: LineSegmentsGeometry
- examples/jsm/lines/Wireframe.js @ 0d671a785318595e3b2b59ba8d631781ac23c034 [*]: Wireframe
- examples/jsm/lines/WireframeGeometry2.js @ ed9145b73cd62882385c8551647a6b18dd272935 [*]: WireframeGeometry2
- examples/jsm/loaders/3DMLoader.js @ 55b04b9f83819623cf34c2f11e249cb6938dbad1 [*]: Rhino3dmLoader
- examples/jsm/loaders/3MFLoader.js @ 918893a73b2213736b7692ae1b8a7412cba60e19 [*]: ThreeMFLoader
- examples/jsm/loaders/AMFLoader.js @ 37e06bfd711b0b54da51750672466e242b5d361e [*]: AMFLoader
- examples/jsm/loaders/BVHLoader.js @ 4dc861d1aa6bbfdf54bfbe7df1a58b1f7ede34e9 [*]: BVHLoader
- examples/jsm/loaders/ColladaLoader.js @ 409df211420b482b932640e12e4495e4ae06bbe8 [*]: ColladaLoader
- examples/jsm/loaders/DDSLoader.js @ 0a533dec1bd3295e8d0b641e9198eb35252233ae [*]: DDSLoader
- examples/jsm/loaders/DRACOLoader.js @ 84a2a813206acc197505d1a2a5eec20f0dd51c2c [*]: DRACOLoader, DRACO_GLTF_CONFIG
- examples/jsm/loaders/EXRLoader.js @ a71e88216f4f12d07db56a51f97b040d061bd412 [*]: EXRLoader
- examples/jsm/loaders/FBXLoader.js @ ba4b2627e4cfedf3afb28f96a2e58702580e953e [*]: FBXLoader
- examples/jsm/loaders/FontLoader.js @ 3c2e37988fba23acaddee3b4731eaa2dab36a6d2 [*]: FontLoader, Font
- examples/jsm/loaders/GCodeLoader.js @ e35e5f70f1d9201655500ab7c7c86bf50b6c4969 [*]: GCodeLoader
- examples/jsm/loaders/GLTFGaussianSplatLoaderExtension.js @ 421a8b9070144c51a511d4c84bc5cd02015edeb6 [*]: GLTFGaussianSplatLoaderExtension
- examples/jsm/loaders/GLTFLoader.js @ bff9db13e5ced104dab15f7799cccb8dc17848a3 [*]: GLTFLoader
- examples/jsm/loaders/HDRLoader.js @ 087b4c5caa835a251672afc31d2038bf9d84d964 [*]: HDRLoader
- examples/jsm/loaders/HDRCubeTextureLoader.js @ 4c9fd7c0751d76ff0b1c67396954de7059646e94 [*]: HDRCubeTextureLoader
- examples/jsm/loaders/IESLoader.js @ 15dc15220d9d53d3fe8b87c1624c11605ef56026 [*]: IESLoader
- examples/jsm/loaders/JXLLoader.js @ 4e9378a103e40926bc46c8127800b79853278868 [*]: JXLLoader
- examples/jsm/loaders/KMZLoader.js @ b6e08511d183dde01ddd799658cd7c0250bba9bb [*]: KMZLoader
- examples/jsm/loaders/KSPLATLoader.js @ 31e46703e3802dc95d720b792c0714dc0eec7402 [*]: KSPLATLoader
- examples/jsm/loaders/KTX2Loader.js @ efe760ee221103b1001ef6a74adaf8f89fce8d05 [*]: KTX2Loader
- examples/jsm/loaders/KTXLoader.js @ 498f1f691e35cb469f371948e5320503f554eb30 [*]: KTXLoader
- examples/jsm/loaders/LDrawLoader.js @ bd565fcd3d4b1ca1d30938f90b2e48764bbe8659 [*]: LDrawLoader
- examples/jsm/loaders/LUT3dlLoader.js @ 7143e0b94abc385e1c7df64c494b7aea1d3e81e9 [*]: LUT3dlLoader
- examples/jsm/loaders/LUTCubeLoader.js @ deadbb93b2ff0d251507fc9de150ad5e80babea3 [*]: LUTCubeLoader
- examples/jsm/loaders/LUTImageLoader.js @ b8dd266913844cb28d0890725621b4a976300655 [*]: LUTImageLoader
- examples/jsm/loaders/LWOLoader.js @ 68aa3c7cd6415de24ffd3dd7e3b8e209faab7617 [*]: LWOLoader
- examples/jsm/loaders/MD2Loader.js @ 8532667c9f617e21450d259e05aee3fdb585046f [*]: MD2Loader
- examples/jsm/loaders/MDDLoader.js @ 66c0ff2b7f57dd5c4cf48c9f00bed022333570e2 [*]: MDDLoader
- examples/jsm/loaders/MTLLoader.js @ 0f883136bb2011fea51efbc7ffd55dbcca33cb48 [*]: MTLLoader
- examples/jsm/loaders/NRRDLoader.js @ da65db42b21b8d8726e2db592cdc5b9e6101d505 [*]: NRRDLoader
- examples/jsm/loaders/OBJLoader.js @ 15217d67c77cfc2d065f59f4a20e5885305c4d90 [*]: OBJLoader
- examples/jsm/loaders/PCDLoader.js @ 700382f50b7eca0907028fad9929c7a8930a2479 [*]: PCDLoader
- examples/jsm/loaders/PDBLoader.js @ 4ba88418e13b590326c9c9c91b3d6ac3ebb7f478 [*]: PDBLoader
- examples/jsm/loaders/PLYLoader.js @ dc64f50f901db39c0167c206ffa7c4846c4fa337 [*]: PLYLoader
- examples/jsm/loaders/PVRLoader.js @ 0cea542b3744645ae9853cd8a34a4f9d654c3fcd [*]: PVRLoader
- examples/jsm/loaders/RGBELoader.js @ 4dc5748da82b9515876a58c7b12b3db2f4d74fbc [*]: RGBELoader
- examples/jsm/loaders/SPLATLoader.js @ 1aa6984095ef52e78b379217938552727ad6482c [*]: SPLATLoader
- examples/jsm/loaders/SPZLoader.js @ 3ea07daa1923ba75f842bc627c3d038a2e8457e1 [*]: SPZLoader
- examples/jsm/loaders/UltraHDRLoader.js @ 4dc8c513ca1fb84f1c0bf579137430c2fda813a7 [*]: UltraHDRLoader
- examples/jsm/loaders/STLLoader.js @ 757f8d9cdb56fb2e3830c193bf7a59f011459c05 [*]: STLLoader
- examples/jsm/loaders/SVGLoader.js @ a392995f151a664a5a03a5c1c479598e832c8b47 [*]: SVGLoader
- examples/jsm/loaders/TDSLoader.js @ 663686591c56f024ad6016a436da62be2c7470a5 [*]: TDSLoader
- examples/jsm/loaders/TGALoader.js @ 8ce01aca986bd19e3959c4b38eaab7551bf0f773 [*]: TGALoader
- examples/jsm/loaders/TIFFLoader.js @ 07b941e966496b5a19c3f09c0f851b02d0743c12 [*]: TIFFLoader
- examples/jsm/loaders/TTFLoader.js @ baa0e68b42d5bfd9e660ea3db1ba399a2a6e2254 [*]: TTFLoader
- examples/jsm/loaders/USDLoader.js @ 1b657516005dd87895804f1ab33ce6665ec346c5 [*]: USDLoader
- examples/jsm/loaders/VOXLoader.js @ 3453d644e116890be87212d9a05107ed43792751 [*]: VOXLoader, buildMesh, buildData3DTexture, VOXMesh, VOXData3DTexture
- examples/jsm/loaders/VRMLLoader.js @ 9117803d655d2c9972c1365a1de8b7ba4bdaeac1 [*]: VRMLLoader
- examples/jsm/loaders/VTKLoader.js @ 85f4c9191c3e64cf4acb15524bfcdea49f3b594d [*]: VTKLoader
- examples/jsm/loaders/XYZLoader.js @ de9097d3286e38b9b6441594913f7f0318c088b2 [*]: XYZLoader
- examples/jsm/materials/LDrawConditionalLineMaterial.js @ 9bb6be87afe1b7dd6118376bfd8c570090df4053 [*]: LDrawConditionalLineMaterial
- examples/jsm/math/Capsule.js @ 9e1d10ab482f452c5deaa69762439b99adb6a2ea [*]: Capsule
- examples/jsm/math/ColorConverter.js @ e8cd596c884c48282fbda2861f01dcd342b765e6 [*]: ColorConverter
- examples/jsm/math/ColorSpaces.js @ 1f588fe0a58f3d82c62c32b3e954ab76744a1ac0 [* as ColorSpaces]: DisplayP3ColorSpace, LinearDisplayP3ColorSpace, DisplayP3ColorSpaceImpl, LinearDisplayP3ColorSpaceImpl, LinearRec2020ColorSpace, LinearRec2020ColorSpaceImpl, ExtendedSRGBColorSpace, ExtendedSRGBColorSpaceImpl
- examples/jsm/math/ConvexHull.js @ 282bae644993aebdd214f43e639ee006a48a21a1 [*]: ConvexHull, Face, HalfEdge, VertexNode, VertexList
- examples/jsm/math/ImprovedNoise.js @ 7fd95418729f4d60f06a122c40625e3e3c8a6144 [*]: ImprovedNoise
- examples/jsm/math/Lut.js @ dc1dfda9a741c03c578ffb4aaed05361ad6951fe [*]: Lut, ColorMapKeywords
- examples/jsm/math/MeshSurfaceSampler.js @ a218f734f24fd72d7b5cbb53cdacfc811ed0b42e [*]: MeshSurfaceSampler
- examples/jsm/math/OBB.js @ 25bb7b073d1d2643037e4777f045dcfae9d32fd2 [*]: OBB
- examples/jsm/math/Octree.js @ b66bb46137d5debca6ad7859065357834c70cf0f [*]: Octree
- examples/jsm/math/SimplexNoise.js @ 3f251002e2b2a319b1491cb8c489128225cfb8e4 [*]: SimplexNoise
- examples/jsm/misc/ConvexObjectBreaker.js @ a6c7ffc972d4c17e2b7843ff8fed0a1e0d30d1ce [*]: ConvexObjectBreaker
- examples/jsm/misc/GPUComputationRenderer.js @ daaee9eb378d7a471fffc6275bec3b81239f3153 [*]: GPUComputationRenderer
- examples/jsm/misc/MD2Character.js @ 9f4355ff0e3e62c7a5a0b268a5d25e82ddb4c908 [*]: MD2Character
- examples/jsm/misc/MD2CharacterComplex.js @ 005a9a5133568eb0bf8fd19960a2c5e06f1da378 [*]: MD2CharacterComplex
- examples/jsm/misc/MorphAnimMesh.js @ d67fd915a351831cc8399eedf56288248597a178 [*]: MorphAnimMesh
- examples/jsm/misc/MorphBlendMesh.js @ 39e9e698adef07cf9ea60d00a7af0877312cb667 [*]: MorphBlendMesh
- examples/jsm/misc/RollerCoaster.js @ 399c9ac2ffbb9e0f82b8a7a73b3d4796d159e408 [*]: RollerCoasterGeometry, RollerCoasterLiftersGeometry, RollerCoasterShadowGeometry, SkyGeometry, TreesGeometry
- examples/jsm/misc/Sculptor.js @ 83a528e6268bb490c213216bfeca3cb8cef9a5f0 [*]: Sculptor
- examples/jsm/misc/TileCreasedNormalsPlugin.js @ 27cc4ca863a044cd74611616fad9c742685393ab [*]: TileCreasedNormalsPlugin
- examples/jsm/misc/TubePainter.js @ f370c14323c08d511c07dd291282254e2b344b1b [*]: TubePainter
- examples/jsm/misc/Volume.js @ 01605f363a19473762aa41d560bbdffbf6a6184d [*]: Volume
- examples/jsm/misc/VolumeSlice.js @ 1a4dbd35f6cedd2d56a28e94d2468f35cff059f6 [*]: VolumeSlice
- examples/jsm/modifiers/CurveModifier.js @ 77a076ee6535906efcdd838a627c8f34bb4ce854 [*]: Flow, InstancedFlow
- examples/jsm/modifiers/EdgeSplitModifier.js @ aae73648d9b57f36286c9388fd0ab5003e3609cd [*]: EdgeSplitModifier
- examples/jsm/modifiers/SimplifyModifier.js @ 437121fcd706a39c0767de4ef964bd3fcf155f4c [*]: SimplifyModifier
- examples/jsm/modifiers/TessellateModifier.js @ f319f2d9d4f4a03fdcd87262559e759763ee13b8 [*]: TessellateModifier
- examples/jsm/objects/GroundedSkybox.js @ 9a09d79b28ea078c366da0e659119e0e25822010 [*]: GroundedSkybox
- examples/jsm/objects/GaussianSplat.js @ f0d8a125e08da85895b84f9a44a8a88e4e5eca26 [*]: GaussianSplat
- examples/jsm/objects/Lensflare.js @ 67bfde8eeb67b20fc51a04cfa507d5673ce61c58 [*]: Lensflare, LensflareElement
- examples/jsm/objects/MarchingCubes.js @ 200d8424f354b3c7b4e73d7ad623601441242176 [*]: MarchingCubes, edgeTable, triTable
- examples/jsm/objects/Reflector.js @ da7c027d52441cb2b4479301898f91b103b42172 [*]: Reflector
- examples/jsm/objects/ShadowMesh.js @ fab5dca0b84372fde972c61d6d589585f17acf7d [*]: ShadowMesh
- examples/jsm/objects/Sky.js @ 19203a2f53269dc7b356b3d797134d702204e4c7 [*]: Sky
- examples/jsm/objects/Water.js @ c39e128de59ee3aa5f26e67c347bffec3adfc818 [*]: Water
- examples/jsm/physics/AmmoPhysics.js @ 1da3fe3f631f3fda6fadfd9123be5c5e35ed52c6 [*]: AmmoPhysics
- examples/jsm/physics/JoltPhysics.js @ 1351076576f78b47e3faf3ef36d7546d583ef708 [*]: JoltPhysics
- examples/jsm/physics/RapierPhysics.js @ da9bb5cad20c1f4f8339b9fb75e513610b19dbaf [*]: RapierPhysics
- examples/jsm/postprocessing/AfterimagePass.js @ a4900c0d9f0675b88bda12fd83ac17eaabfc6ac1 [*]: AfterimagePass
- examples/jsm/postprocessing/BloomPass.js @ 0b2b8cbb1b0882eb6bbe42592eaab75b52244ea3 [*]: BloomPass
- examples/jsm/postprocessing/BokehPass.js @ 30444657b4ab855443100566db52a0d483026c9f [*]: BokehPass
- examples/jsm/postprocessing/ClearPass.js @ 9b1cc0e1cce8ecac4a7ea09c86382ed4cd87a0c2 [*]: ClearPass
- examples/jsm/postprocessing/CubeTexturePass.js @ 8089e2b42d5255860bab9ef1c2557022817146c1 [*]: CubeTexturePass
- examples/jsm/postprocessing/DotScreenPass.js @ 8efc56be1b791d2711687627901fcc59a6e0f672 [*]: DotScreenPass
- examples/jsm/postprocessing/EffectComposer.js @ 0cb7d729f8fae1583328535f2de45610afb08a84 [*]: EffectComposer
- examples/jsm/postprocessing/FXAAPass.js @ 50c5287610ca5dc0b7f097caf86064015385dbe9 [*]: FXAAPass
- examples/jsm/postprocessing/FilmPass.js @ 00017af6c3cd2c4244faba181b86130230f5f5fc [*]: FilmPass
- examples/jsm/postprocessing/GlitchPass.js @ eba211c728631fcdea412a3d34d2718bd2cbef7a [*]: GlitchPass
- examples/jsm/postprocessing/HalftonePass.js @ 5445cdcbd922e68b0eb48b4c04b2d1725d9928a3 [*]: HalftonePass
- examples/jsm/postprocessing/LUTPass.js @ d48d9232b9ce92b39c3203ae91049d0bbdb892f5 [*]: LUTPass
- examples/jsm/postprocessing/MaskPass.js @ 3a2afff8cf261faa6972d87c4843580901eac7ad [*]: MaskPass, ClearMaskPass
- examples/jsm/postprocessing/OutlinePass.js @ 880aab47b6f85f8b20d95b2aaf14c0cc82c9b9c1 [*]: OutlinePass
- examples/jsm/postprocessing/OutputPass.js @ 1366c6e1906e22cb556d24ae58bcf9efc24cca33 [*]: OutputPass
- examples/jsm/postprocessing/Pass.js @ 50acb4784ee0d67f34f5efcb574b55d0b083c81b [*]: Pass, FullScreenQuad
- examples/jsm/postprocessing/RenderPass.js @ e8428a1c7ef849f69cd5c6d576b003520955ba81 [*]: RenderPass
- examples/jsm/postprocessing/RenderPixelatedPass.js @ 4eebcfa3f5ab83fcaf9e9037a7547a42b80345af [*]: RenderPixelatedPass
- examples/jsm/postprocessing/RenderTransitionPass.js @ 7008604526e13616da9ab1b931f9bc69ac44ffb6 [*]: RenderTransitionPass
- examples/jsm/postprocessing/SMAAPass.js @ e330f9048562e08168233513a8f701e801e65e73 [*]: SMAAPass
- examples/jsm/postprocessing/SSAARenderPass.js @ 797c466f1f49c76ec736f0f7c0f5614f6192f369 [*]: SSAARenderPass
- examples/jsm/postprocessing/ShaderPass.js @ ce72fcf13ec3daff78b940fe2bfc78def01729e8 [*]: ShaderPass
- examples/jsm/postprocessing/TexturePass.js @ 649a235416d3a1194c9e0509140e3f21c9a7f209 [*]: TexturePass
- examples/jsm/postprocessing/UnrealBloomPass.js @ ab847c27366d8b5d4e6437b2837e6d1e535a45b2 [*]: UnrealBloomPass
- examples/jsm/renderers/Projector.js @ 3027ac71c47a20e7dc1a728bd8074035715ba04a [*]: RenderableObject, RenderableFace, RenderableVertex, RenderableLine, RenderableSprite, Projector
- examples/jsm/renderers/SVGRenderer.js @ bbb102e71bebdf5e8c2bd8333193aacbd856c92a [*]: SVGObject, SVGRenderer
- examples/jsm/shaders/AfterimageShader.js @ feea31b7e44252c05ddbf5fddc3f64f44b743877 [*]: AfterimageShader
- examples/jsm/shaders/BleachBypassShader.js @ 08dfa505dfa59a324e8e40f0a7012a675d2ac0d4 [*]: BleachBypassShader
- examples/jsm/shaders/BokehShader.js @ f812757295809655f64446e45f9e4b91ef1dfa2e [*]: BokehShader
- examples/jsm/shaders/BokehShader2.js @ 7853a867124f4e636a7053098854b27467d8e329 [{ BokehShader as BokehShader2 }]: BokehShader, BokehDepthShader
- examples/jsm/shaders/BrightnessContrastShader.js @ 59179c52f1af31d4a86097edb5fb9f8495a47c1b [*]: BrightnessContrastShader
- examples/jsm/shaders/ColorCorrectionShader.js @ 0ae42d99de7fd0cc964dd2cc3beb35c554bc05ba [*]: ColorCorrectionShader
- examples/jsm/shaders/ColorifyShader.js @ 029671fff857e6108d2e7663d1ca269d17c46db8 [*]: ColorifyShader
- examples/jsm/shaders/ConvolutionShader.js @ 5db1cdf2bef318ec914f59da43d5c300c6886c89 [*]: ConvolutionShader
- examples/jsm/shaders/CopyShader.js @ 6deb24849e1dd080f35af75728d29028920f1fb3 [*]: CopyShader
- examples/jsm/shaders/DigitalGlitch.js @ 23e873bcede6b00ac0c691dcf955a4d2aec82152 [*]: DigitalGlitch
- examples/jsm/shaders/DotScreenShader.js @ 674ef83a255d90831839b541556e8fed97bde881 [*]: DotScreenShader
- examples/jsm/shaders/FXAAShader.js @ 184474d3c1889d20f0621beb5d0f8432c82e64d5 [*]: FXAAShader
- examples/jsm/shaders/FilmShader.js @ 9f9b7fba395859fdaddd00495c23c804b9a36cc9 [*]: FilmShader
- examples/jsm/shaders/FocusShader.js @ f68cb2e7842f7f9bfd602dba1f4346f0ef6d1f7d [*]: FocusShader
- examples/jsm/shaders/HalftoneShader.js @ afafea3ac785aadd086adbfbc23855c0a6175e38 [*]: HalftoneShader
- examples/jsm/shaders/HorizontalBlurShader.js @ 46c7892a4d29290796dc14457bb557344600aad4 [*]: HorizontalBlurShader
- examples/jsm/shaders/HorizontalTiltShiftShader.js @ 2d4a90261064c57ebe48b603f7b69bbf182bbd5d [*]: HorizontalTiltShiftShader
- examples/jsm/shaders/HueSaturationShader.js @ 08bf3cd6b4929aa1f79886a820f82570d129edff [*]: HueSaturationShader
- examples/jsm/shaders/KaleidoShader.js @ c9e14078894740722918da946c43e8fc18257e79 [*]: KaleidoShader
- examples/jsm/shaders/LuminosityHighPassShader.js @ b27fd710bbcfbcbce52c920e8e9ec53a4b09f278 [*]: LuminosityHighPassShader
- examples/jsm/shaders/LuminosityShader.js @ 6e2ef6107fb322eeb154179fcbd85aa9972c9470 [*]: LuminosityShader
- examples/jsm/shaders/MirrorShader.js @ 7850e0f206297fb5a208d09d34511e98fc083df2 [*]: MirrorShader
- examples/jsm/shaders/OutputShader.js @ 5f257829fe655f74252d67585e1d63e035c05b67 [*]: OutputShader
- examples/jsm/shaders/RGBShiftShader.js @ acbe4413cb1cbb088459ddca70bafe2790a7e49c [*]: RGBShiftShader
- examples/jsm/shaders/SMAAShader.js @ 7698f6c92d94bfb9ea9c47ccdf0a32d8bca71720 [*]: SMAAEdgesShader, SMAAWeightsShader, SMAABlendShader
- examples/jsm/shaders/SepiaShader.js @ 970d4af003e4150c2d5527d9bc0d7960a7b330c6 [*]: SepiaShader
- examples/jsm/shaders/SobelOperatorShader.js @ 43d190f93a7295f5a9c1a90a2163d0212d1ff47b [*]: SobelOperatorShader
- examples/jsm/shaders/TechnicolorShader.js @ 699b44ca8657a041ba0a7c860878fbe0f8a7ba5b [*]: TechnicolorShader
- examples/jsm/shaders/ToonShader.js @ daddc1c83b82987c7d3e1f93cf2dc716c1f8b18a [*]: ToonShader1, ToonShader2, ToonShaderHatching, ToonShaderDotted
- examples/jsm/shaders/TriangleBlurShader.js @ 54d7f315ee233dc8263ca19087a81c9267c8fd58 [*]: TriangleBlurShader
- examples/jsm/shaders/VelocityShader.js @ 9c5ef710fa3864b8245b84082e5d63e9c5c38ec6 [*]: VelocityShader
- examples/jsm/shaders/VerticalBlurShader.js @ e4c953a8c4a6c952032d7cf427404f0a964696ab [*]: VerticalBlurShader
- examples/jsm/shaders/VerticalTiltShiftShader.js @ f4442b4ef84b05c6a4a96dc11123c1ff8644d949 [*]: VerticalTiltShiftShader
- examples/jsm/shaders/VignetteShader.js @ 3ac5845ac21861413c9b5189072f9e1ecf3352b9 [*]: VignetteShader
- examples/jsm/shaders/VolumeShader.js @ 02f47ca838e967ce1cd09720582e15a7eee8795e [*]: VolumeRenderShader1
- examples/jsm/textures/FlakesTexture.js @ c0f4986d069ec913e1ddc54073a25fff826ec99d [*]: FlakesTexture
- examples/jsm/utils/BufferGeometryUtils.js @ e6bdf1728bac0e2a2cda672ed8663801ca52f017 [* as BufferGeometryUtils]: computeMikkTSpaceTangents, mergeGeometries, mergeAttributes, deepCloneAttribute, deinterleaveAttribute, deinterleaveGeometry, interleaveAttributes, estimateBytesUsed, mergeVertices, remapAttribute, toTrianglesDrawMode, computeMorphedAttributes, mergeGroups, toCreasedNormals
- examples/jsm/utils/CameraUtils.js @ c50551356aff3beed3e4f9e1967268c513c8035a [* as CameraUtils]: frameCorners
- examples/jsm/utils/ColorUtils.js @ f24cc18c0dd53d1e137ebd5c5d25c2959443ec2f [* as ColorUtils]: setKelvin
- examples/jsm/utils/GeometryCompressionUtils.js @ a41f8b8d96b7d656386428db99ed6037a0d800af [* as GeometryCompressionUtils]: compressNormals, compressPositions, compressUvs
- examples/jsm/utils/GeometryUtils.js @ dbff5cfcc43159d80e1775cbf3c19de0029646f4 [* as GeometryUtils]: hilbert2D, hilbert3D, gosper
- examples/jsm/utils/LDrawUtils.js @ 70814dd8467f202aa0da9a7cdad3cc64932260c8 [*]: LDrawUtils
- examples/jsm/utils/SceneOptimizer.js @ 75eaa15b1db859e00f06b75a0d48926e4706352f [*]: SceneOptimizer
- examples/jsm/utils/SceneUtils.js @ caad295309a617fd0ebc70f55b0f29991926daa8 [* as SceneUtils]: createMeshesFromInstancedMesh, createMeshesFromMultiMaterialMesh, createMultiMaterialObject, reduceVertices, sortInstancedMesh, traverseGenerator, traverseVisibleGenerator, traverseAncestorsGenerator
- examples/jsm/utils/ShadowMapViewer.js @ 723d0e09f90dfde30f4a47cf34ce9344ed651371 [*]: ShadowMapViewer
- examples/jsm/utils/SkeletonUtils.js @ 836c2e2bf2be3c5c5fd6b65ed260f84b3d589258 [* as SkeletonUtils]: retarget, retargetClip, clone
- examples/jsm/utils/SortUtils.js @ 84df1828ecc472c27ca01e3f2244aad49d1499d0 [* as SortUtils]: radixSort
- examples/jsm/utils/WebGLTextureUtils.js @ 31242cbf99c248f0c22ca20118b3a3f30dc99c0b [*]: decompress
- examples/jsm/utils/UVsDebug.js @ ee733f800b0cc1757efd6b6c1dafe6b2ff8efef6 [*]: UVsDebug
- examples/jsm/utils/unwrapUVs.js @ d3f6cabbf006a8b708a49b6b5dce256411837492 [*]: unwrapUVs

## Excluded host/device/UI adapter roots (not expanded)
- examples/jsm/capabilities/WebGL.js [{ default as WebGL }] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/controls/ArcballControls.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/controls/DragControls.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/controls/FirstPersonControls.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/controls/FlyControls.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/controls/MapControls.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/controls/OrbitControls.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/controls/PointerLockControls.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/controls/TrackballControls.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/controls/TransformControls.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/helpers/PositionalAudioHelper.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/interactive/HTMLMesh.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/interactive/InteractiveGroup.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/interactive/SelectionHelper.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/misc/Gyroscope.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/renderers/CSS2DRenderer.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/renderers/CSS3DRenderer.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/utils/WorkerPool.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/ARButton.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/OculusHandModel.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/OculusHandPointerModel.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/Text2D.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/VRButton.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/WebGLXRFallback.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/XRButton.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/XRControllerModelFactory.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/XREstimatedLight.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/XRHandMeshModel.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/XRHandModelFactory.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/XRHandPrimitiveModel.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.
- examples/jsm/webxr/XRPlanes.js [*] — host/platform/out-of-scope path, leaf not fetched/expanded.

Core/addons scope distinction: Addons entrypoint is separate from Three.Core/Three.js/WebGPU/TSL core. Existing RoundedBoxGeometry and GLB import/export cover only a subset of these addon functions; ordinary loaders/exporters, geometry, math, helpers, shaders, postprocessing, tools and effects need explicit Rust API/module status. Namespace members should remain grouped under their facade (e.g. BufferGeometryUtils, Curves and NURBSUtils), not flatten arbitrarily. Do not substitute a CPU preview or unavailable placeholder as full feature. Retain source license notices if adapting source; no protected assets copied. No tests, builds, repo modifications.
### Later source-stage implementation note

`HDRLoader` / `RGBELoader` and `TGALoader` have bounded local Rust codec subsets; see [`hdr.rs`](src/hdr.rs), [`tga.rs`](src/tga.rs) and THREE_R188.md limitations. Other HDR/EXR/DDS/UltraHDR and host-specific loader families remain distinct. No cloud tests invoked.

`DDSLoader` now has bounded unsigned BC1–5 2D/array/six-face cube resource loading and explicit CPU BC decode in `dds.rs` / `bc_decode.rs`; no claim for all DXGI/ETC/BC6/7/volume formats.

`SVGLoader` local ordinary path/filled-shape subset is now implemented in `svg.rs` and `svg_path_data.rs`; full SVG XML/render/style/stroke/text/external resource semantics remain explicitly unsupported.

- VertexNormalsHelper and VertexTangentsHelper now have native typed world-space line snapshot implementations and explicit update; LightProbeHelper remains deprecated/non-rendering upstream, not mapped to a fake implementation.

- FontLoader/Font and TextGeometry now have native local typeface JSON and outline extrusion subsets (not TTF or shaping). No font assets bundled; see ShapeFillRule and TextGeometryOptions.

- TTFLoader native original static glyf/loca, cmap4/12, quadratic/composite outline subset, caller bytes to Font; not a full opentype.js equivalent. See HANDOFF.

- TTFLoader WOFF1 TrueType wrapper now reconstructs bounded sfnt and reuses native glyph decoding. WOFF2 and CFF remain unsupported.

- TTFLoader accepts selected static glyf TTC v1/v2 face and offers metadata face count/name; CFF/CFF2/variable decode still unsupported.

- TTFLoader static CFF1 Type2 ordinary outline subset now includes CID FDSelect 0/3 and common subroutines/paths, still not full opentype.js parity (CFF2, variable, exotic operators/FD matrix rejected).
