# Three.js r188 源码逐项对照台账

固定参照：[mrdoob/three.js r188](https://github.com/mrdoob/three.js/tree/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src)，commit `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`（MIT）。Rust 当前源码核验基点 `fe356d4715537a0c7be70597b570f608bcab09d2`，仅 three/modeling 开发分支。**这是持续查漏台账，不是完成度百分比。**

状态定义：
- 已实现：核对了具体 Rust 实现的功能，非声称通过所有兼容性或运行测试。
- 部分：有实质实现，但原版契约、表现或平台/序列化/生命周期/所有权不同；列明限制。
- 缺失：当前已核对范围没有对应实现。
- 本地专项：由本地维护者负责修订、专项对照或视觉验收，云端不重复。
- 后续门控：动画/骨骼、实时渲染/GPU 或平台特有接口；当前不启动该阶段。
- 未审：只完成源码名录或符号提取，尚未核验 Rust 对应实现，**不能计为实现或缺失**。

## 文件与符号台账

- [完整 src 文件索引](docs/r188/source-tree.md)：来自固定 Git tree 的实际 767 个文件（其中 766 个 JavaScript），不是兼容性计数。每个文件均保留，不从文件名推断功能。
- [Core / Scene / Objects / Camera / Light / Material 逐符号清单](docs/r188/core-scene.md)：首轮直接源码方法/字段 1071 行均已分类，含 native 等价、部分、缺失、本地及门控；并非所有间接定义、构造器动态属性、继承细节或行为都完成审核。该表不展开后端节点图、浏览器权限或平台设备交互的内部代码。
- [UniformsUtils 逐符号清单](docs/r188/uniforms.md)：纯内存 typed uniform map clone/merge/group clone；运行验证待本地。
- [GeometryCompressionUtils addon 逐符号清单](docs/r188/geometry-compression.md)：native standalone CPU encoding/decoding payload；非原版字节兼容，GPU 阶段未启动。
- [SceneUtils addon 逐符号清单](docs/r188/scene-utils.md)：静态 instance 重排/展开、multi-material object、lazy traversal。
- [CameraUtils addon 逐符号清单](docs/r188/camera-utils.md)：off-axis rectangle framing, native clip-space projection / inverse。
- [SelectionBox addon 逐符号清单](docs/r188/selection-box.md)：普通静态场景中心/instance origin 矩形选择，精确 Three perspective frustum 差异留本地。
- [SortUtils / Halton / BoxLineGeometry addon 逐符号清单](docs/r188/basic-addons.md)：stable u32 radix sorting、低差异序列、segmented box cage。
- [OctreeHelper / RectAreaLightHelper addon 逐符号清单](docs/r188/debug-helpers.md)：静态 debug wire geometry 和 area light rectangle，不涉及实际渲染。
- [普通数学类逐符号源码索引](docs/r188/math-classes.md)：21 类的直接符号、native 路径和未解决项；不代表数值兼容。
- [普通空间与色温 addon](docs/r188/spatial-addons.md)：ColorUtils Kelvin、OBB、Capsule、MeshSurfaceSampler、ConvexHull、Octree 的直接符号。
- [普通addon 9目录117文件](docs/r188/ordinary-addons.md)：45部分/11本地/57门控/4未审；Claude独立分工已注明，不重复新增其 math/noise/geometries/modifiers。
- [Gyroscope 静态继承矩阵](docs/r188/gyroscope.md)：继承世界位置/scale、保留local rotation，不live图或传感器。
- [根导出直接清单](docs/r188/root-exports.md)：224 Core展开、8 WebGL、36 WebGPU named、19 NodeMaterial门控、211 constants名字；非兼容率。
- [UniformsLib 静态16组](docs/r188/uniforms-lib.md)：typed unbound/empty/properties defaults，无shader执行。
- [SceneOptimizer 保守空group清理](docs/r188/scene-optimizer.md)：明确保留 authored meta/LOD结构，不做自动批处理或资源释放。
- [核心13 helper直接符号表](docs/r188/helpers.md)：CPU diagnostic update/显式arrow/axes state；非live绑定。
- [ShadowMesh 平面投影矩阵](docs/r188/shadow-mesh.md)：r188与native符号约定分离，不含Mesh/stencil/render。
- [ImpostorAtlas 静态多视角布局](docs/r188/impostor-atlas.md)：原view/atlas/orthographic extents数据，实际bake与渲染门控。
- [Volume 标量体数据](docs/r188/volume.md)：typed grid、索引/map/minmax、本地轴切片，不含loader/RAS/renderer。
- [核心 Geometry 22文件构造与数据直接符号](docs/r188/geometries.md)：21构造类+导出barrel，精度/拓扑本地。
- [Wide line 静态数据](docs/r188/wide-lines.md)：原模板、endpoint/color/distance instances，不含shader/画线宽度。
- [Curve/Path 普通直接符号](docs/r188/curves.md)：2D/3D typed JSON，Frenet/原几何精度本地。
- [SunLight 阴影级联静态规划](docs/r188/sun-shadow-layout.md)：2 cascade split/atlas inset/fade，未做实际阴影。
- [LightProbeGrid authored SH](docs/r188/light-probe-grid.md)：静态数据/采样，不含GPU bake、渲染。
- [Arena 快照 frustum planning](docs/r188/arena-culling.md)：显式caller bounds/disabled 策略，非renderer原flag。
- [UVsDebug 展示数据](docs/r188/uv-debug.md)：indexed/nonindexed 轮廓和结构化标注，不含DOM/栅格。
- [GeometryUtils 程序路径](docs/r188/procedural-paths.md)：Hilbert 2D/3D、Gosper 静态点列表。
- [ColorManagement 和普通 Extras 对照](docs/r188/color-management.md)：颜色元数据、纯工具及本地/门控边界。
- [MathUtils 逐符号清单](docs/r188/math-utils.md)：核对标量函数、重复轴 proper Euler 和 native r188 Mulberry32。
- [r188 几何严格数组对照脚本](tests/r188_parity.mjs)：固定官方源码、相同参数、逐 position/normal/uv/index 严格顺序比较；展开诊断不算严格通过。

## 本地专项交接

| r188 能力 | Rust 路径 | 状态 / 证据 |
|---|---|---|
| ExtrudeGeometry bevel 外扩、厚度、形状 cap/side UV/normal/index | src/shape.rs, src/shape_earcut_r188.rs | 已实现（有效简单轮廓范围；10/10 实际专项样本，位置和 UV 精确，法线最大绝对误差 1.19e-7，无索引一致；complex self-intersection recovery/split 尚未移植） |
| Curve.computeFrenetFrames / TubeGeometry / TorusKnotGeometry | src/curves.rs, src/primitives.rs | 本地专项 |
| PolyhedronGeometry(radius,detail) 线性细分 | src/primitives.rs | 本地专项 |
| Sphere/Cylinder/Cone/Capsule/Polyhedron/RoundedBox UV | src/primitives.rs | 本地专项 |
| LatheGeometry normals weighting | src/primitives.rs | 本地专项 |
| Box/Plane/Sphere triangle index order | src/primitives.rs | 本地专项 |
| Matrix4.lookAt 仅朝向；显式 view matrix 及迁移 | src/math_extended.rs, src/cameras.rs | 本地专项 |
| PMREM 粗糙度环境预滤 / render_camera AA | src/studio.rs, src/environment_sh.rs 等 | 本地专项，勿将 CPU 近似表述为原版实测 |
| 空 BufferGeometry.merge | src/geometry.rs | 本地专项 |

本阶段新增 SceneArena 稳定 ID 子树遍历、克隆与世界转换（1814f8c）；分离 RGB/alpha 混合与 JSON（14f6d2e）；ArrayCamera viewport/culling plan（175319c）；LightShadow atlas 投影及状态（fe356d4）；本台账提交同时增加 BatchedMesh::prepare_draws_by 对应 setCustomSort（每个 draw plan 传 typed comparator，保留深度与稳定排序）。除之前用户授权的 Extrude 专项，不主动云端编译/测试；本地运行验证待完成。

后续修改必须增加相应具体符号行或更新其状态；不以类名存在、导出数量或文件数量替代功能验证。
