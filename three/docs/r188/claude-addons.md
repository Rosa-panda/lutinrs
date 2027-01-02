# Claude addons 独立台账（r188 examples/jsm：math / noise / geometries / modifiers）

固定参考：mrdoob/three.js `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`（r188）。
分支：`claude/three-addons`，从 `three/modeling` 拉出，草稿 PR 目标 `three/modeling`。

## 分工（2027-01-03 Tyler 确认，pipi 已同意）

- **Claude（本分支）**：r188 `examples/jsm/math`（含 ImprovedNoise / SimplexNoise 噪声）、`examples/jsm/geometries`、`examples/jsm/modifiers` 里的缺项。只新建自己的文件；共用文件只在 `src/lib.rs` 末尾每个模块加一行 `mod …; pub use …;`。不改 `Cargo.toml`，不加第三方依赖。
- **pipi**：核心、场景、材质、资产导入导出、#183 GPU；主台账 `R188_PARITY.md`、`API.md`、`docs/r188/ordinary-addons.md` 归 pipi。Claude 不改这些文件，也不改 pipi 已提交的实现文件（noise.rs、color_addons.rs、parametric.rs、decal.rs、hull.rs、modifiers.rs、simplify.rs、spatial*.rs、surface_sampler.rs、addon_utils.rs、font.rs、primitives.rs 等）。
- **本地（GPT）**：测试、数值精度、视觉验收、疑难；#186 的几何精度 / 布尔 / 视觉 / 测试不碰。R188_PARITY.md「本地专项交接」表里的条目不碰。
- 分工边界有变动时在 PR 里用短评论对齐（#182 与本分支的草稿 PR）。本文件同时记录结论。

## 状态总表（25 个 r188 文件）

状态：**新增** = 本分支新写的源码级复刻；**已有** = pipi 先前实现（路径见右列，Claude 未改动，也未逐方法复核，沿用 ordinary-addons.md 的「部分」结论）；**门控** = 需要渲染器 / GPU，不在本分支范围。

| r188 文件 | 符号 | Rust 路径 | 状态 |
|---|---|---|---|
| geometries/LoftGeometry.js | LoftGeometry | src/loft_geometry.rs `LoftGeometry`, `LoftOptions` | **新增** |
| geometries/TeapotGeometry.js | TeapotGeometry | src/teapot_geometry.rs `TeapotGeometry`, `TeapotOptions` | **新增** |
| modifiers/CurveModifier.js | Flow, InstancedFlow | src/curve_modifier.rs `Flow`, `InstancedFlow`, `FlowSplineTexture`, `FlowUniforms`, `flow_modify_vertex_shader` | **新增**（CPU 半边 + 着色器文本；见下） |
| modifiers/CurveModifierGPU.js | Flow, InstancedFlow（TSL/WebGPU 节点版） | — | 门控（#183 / 渲染阶段） |
| geometries/BoxLineGeometry.js | BoxLineGeometry | src/addon_utils.rs | 已有 |
| geometries/ConvexGeometry.js | ConvexGeometry | src/hull.rs | 已有 |
| geometries/DecalGeometry.js | DecalGeometry, DecalVertex | src/decal.rs；src/decal_vertex.rs | 已有；DecalVertex 由 Claude 补（第二批） |
| geometries/ParametricFunctions.js | klein, plane, mobius, mobius3d | src/parametric.rs | 已有（另多一个 curved_plane） |
| geometries/ParametricGeometry.js | ParametricGeometry | src/parametric.rs | 已有 |
| geometries/RoundedBoxGeometry.js | RoundedBoxGeometry | src/primitives.rs | 已有（UV 属本地专项） |
| geometries/TextGeometry.js | TextGeometry | src/font.rs | 已有 |
| math/Capsule.js | Capsule | src/spatial_shapes.rs | 已有 |
| math/ColorConverter.js | ColorConverter | src/color_addons.rs | 已有 |
| math/ColorSpaces.js | DisplayP3 / LinearDisplayP3 / LinearRec2020 / ExtendedSRGB 及 Impl | src/math_foundations.rs（静态 P3 元数据）；src/color_spaces.rs | 已补（第二批）：四个 Impl、色彩空间名、按名字注册的 ColorSpaceRegistry |
| math/ConvexHull.js | ConvexHull, Face, HalfEdge, VertexNode, VertexList | src/hull.rs；src/convex_hull_graph.rs | 已有；Face / HalfEdge 只读视图由 Claude 补（第二批），VertexNode / VertexList 不适用 |
| math/Halton.js | Halton | src/addon_utils.rs | 已有 |
| math/ImprovedNoise.js | ImprovedNoise | src/noise.rs | 已有 |
| math/Lut.js | Lut, ColorMapKeywords | src/color_addons.rs | 已有（DOM canvas 除外） |
| math/MeshSurfaceSampler.js | MeshSurfaceSampler | src/surface_sampler.rs | 已有 |
| math/OBB.js | OBB | src/spatial_shapes.rs | 已有 |
| math/Octree.js | Octree | src/spatial.rs；src/octree_collision.rs | 已有；穿透查询由 Claude 补（第二批） |
| math/SimplexNoise.js | SimplexNoise | src/noise.rs | 已有 |
| modifiers/EdgeSplitModifier.js | EdgeSplitModifier | src/modifiers.rs | 已有 |
| modifiers/SimplifyModifier.js | SimplifyModifier | src/simplify.rs | 已有 |
| modifiers/TessellateModifier.js | TessellateModifier | src/modifiers.rs | 已有 |

说明：ordinary-addons.md 把 LoftGeometry / TeapotGeometry 标为「本地专项（无 native 实现，拓扑留本地）」。按 2027-01-03 的分工，缺项实现归本分支，所以这里写了源码级复刻；**拓扑、精度、视觉验收仍归本地**。如果本地或 pipi 认为这两项应由本地从零写，直接不合并这两个文件即可，它们互不依赖。

## 新增文件细节与已知差异（交本地验收）

### src/loft_geometry.rs — LoftGeometry

- 逐行复刻：行 U 按相邻截面对应点平均弧长，列 V 按截面周长；closed 时每行重复首点并在接缝处平均法线；Newell 法求 cap 法线、背离相邻截面、投影到 cap 平面、顺时针则反转、cap 顶点不与侧面共享。
- 数值：和 JS 一样在 f64 里算、按 Float32 存。`computeVertexNormals` 按 r188 逻辑（`cb × ab`，每次写回 Float32 累加后归一）在文件内复刻，没调用 `BufferGeometry::compute_vertex_normals`（那个用 f32 `(b-a)×(c-a)`）。
- 差异 1：输入不合法（少于 2 个截面、点数不一致）返回 `GeometryError`，r188 是 `console.error` 后给空几何体。
- 差异 2：cap 三角化用本 crate 的 `ShapeUtils::triangulate_shape`，不是 Earcut。简单凸截面三角形集合应一致，顺序可能不同；有重复非闭合点的截面会报错（Earcut 会容忍）。cap 的 2D 轮廓是 f32 `Vector2`（JS 为 f64）。
- 待本地：与 r188 输出逐顶点 / 逐索引对照（开口 / 闭合、带 / 不带 cap、非共面截面）。

### src/teapot_geometry.rs — TeapotGeometry

- 补丁表与顶点表从 r188 源文件逐字转写（512 个索引、290 个顶点）。
- Bezier 求值：`ms` 基矩阵、`mgm = msᵀ · G · ms`、`applyMatrix4` 后与 t 向量点积、s/t 导数叉积求法线、极点（x=y=0）法线特判、fitLid 1.077、非 blinn 1.3 高度缩放、坐标轴交换 (x, z−h/2, −y)、UV (1−t, 1−s) 全部按源码；f64 计算、Float32 存储；退化三角形比较 Float32 存储值，与源码一致。
- 索引数组保持源码的固定长度（不足补 0，超出截断）；默认参数实测 6320 个三角形，无补零。
- 差异：bottom / lid / body 全为 false 时 r188 给空几何体，这里返回 `GeometryError::Empty`；segments 上限 1024。未做 `computeBoundingSphere`（crate 的包围盒按需计算）。
- 待本地：与 r188 输出逐值对照（默认、segments=2、blinn=false、fitLid=false、各部件开关组合）。

### src/curve_modifier.rs — Flow / InstancedFlow

- CPU 半边按源码：1024 × (4 × 曲线数) RGBA 半浮点纹理；`arcLengthDivisions = 512`、`getSpacedPoints(1024)`、`computeFrenetFrames(1024, true)`；写入用 r188 的 `DataUtils.toHalfFloat`（先 Float32、再查表**截断**），文件内私有实现，因为 crate 的 `DataUtils::to_half_float` 是就近偶数舍入。
- `computeFrenetFrames` 在本文件私有复刻了 r188 版本（`getTangentAt` + `makeRotationAxis`），没有改 `src/curves.rs`（Curve.computeFrenetFrames 属本地专项）。本地若统一了 Frenet 实现，可以把这里换成公共版本。
- `getLength()` 用默认 200 段（首次 updateCurve 的 JS 行为；同一 JS 曲线对象第二次传入会沿用 512 段，这里不模拟这个缓存副作用）。
- 着色器半边：原生材质没有 `onBeforeCompile`，所以给了两样东西：`flow_modify_vertex_shader(vertex_shader, number_of_curves)` 做和源码一样的文本替换（给 GL 后端用）；`Flow::deform_vertex` / `deform_geometry` 在 CPU 上按改写后的顶点着色器逻辑求值（LinearFilter + S 向 RepeatWrapping 的线性采样、T 向按源码实际效果 ClampToEdge，因为源码写的是 `wrapY`）。
- `deform_geometry` 假定 modelMatrix 为单位阵，并把弯曲后的法线归一（相当于片元阶段）；与 GPU 结果的差异（GPU 插值精度、半浮点滤波精度）待本地对照。
- `InstancedFlow` 由调用方传入实例化网格值和实例数；实例矩阵为列主序 `[f32; 16]`，`writeChanges` 写 (曲线长度, 曲线号, 偏移) 平移；未设置曲线时长度为 NaN，与源码 `undefined` 一致。`setCurve` 除 NaN 外还拒绝负数 / 非整数。
- 源码里克隆网格、逐材质克隆并 patch 着色器这一步没有原生等价，`Flow<T>` 只持有调用方给的对象值。
- 门控：真正的 GPU 变形（材质 patch 后渲染）和 CurveModifierGPU.js 留给渲染 / GPU 阶段。
- 待本地：纹理逐 texel 与 r188 对照；`deform_vertex` 与 WebGL 输出对照；闭合 / 非闭合曲线、多曲线、实例化。

## 第二批（已补）

### math/ColorSpaces.js → src/color_spaces.rs

- 导出：`DISPLAY_P3_COLOR_SPACE` 等色彩空间名（与 r188 字符串一致，另含 core 的 `srgb`、`srgb-linear`），`DISPLAY_P3_COLOR_SPACE_IMPL`、`LINEAR_DISPLAY_P3_COLOR_SPACE_IMPL`、`LINEAR_REC2020_COLOR_SPACE_IMPL`、`EXTENDED_SRGB_COLOR_SPACE_IMPL`，类型 `ColorSpaceImpl`、`WorkingColorSpaceConfig`、`OutputColorSpaceConfig`、`ToneMappingMode`。
- 因为 crate 现有 `ColorSpace` 是封闭枚举（pipi 的 core 文件），没有改它；另给一个按字符串注册的 `ColorSpaceRegistry`，对应 r188 ColorManagement 的 `enabled`、`workingColorSpace`、`define`、`convert`、`workingToColorSpace`、`colorSpaceToWorking`、`getPrimaries`、`getTransfer`、`getToneMappingMode`、`getLuminanceCoefficients`、`_getMatrix`、`_getDrawingBufferColorSpace`、`_getUnpackColorSpace`。`new()` 只含 core 两个 sRGB 空间，`with_addon_spaces()` 再 define 四个 addon 空间。
- 已知差异：
  - 数值用 f64 计算，写回 f32 的 `Color`。
  - r188 比较 `primaries` 用数组引用；这里比较数值。内置空间共享数组时两者一致；用户自己 define 的「数值相同、数组不同」的空间，r188 会多乘一次矩阵，这里不会。
  - JS 读到未定义空间会抛 TypeError，这里返回 `ColorSpaceError::Unknown`；Rec2020-Linear 没有 outputColorSpaceConfig，`getToneMappingMode` 在 r188 会抛错，这里返回 `ColorSpaceError::MissingConfig`。
  - 传输函数用 r188 core 原式（`0.0773993808`、指数 `0.41666`），不夹紧；与 pipi 的 `ColorManagement::convert`（1/12.92、1/2.4）在末位可能不同，两者并存，未合并。
  - 没有接进渲染器、纹理解码或 `Color` 的 API；要不要让 core 的 `ColorSpace` 改用这个注册表，由 pipi 决定。
- 自查（非测试）：线性 sRGB 纯红转 Rec2020 线性得 (0.6274, 0.0691, 0.0164)，sRGB 纯红转 Display P3 得 (0.9175, 0.2003, 0.1386)，与我记得的常见参考值相符（未联网核对）。待本地逐值对照 r188。

### geometries/DecalGeometry.js 的 DecalVertex → src/decal_vertex.rs

- `DecalVertex{position,normal:Option<Vector3>}`，`clone()` 用 `Clone`。现有 `DecalGeometry` 内部裁剪顶点没有改用它。

### math/ConvexHull.js 的 Face / HalfEdge → src/convex_hull_graph.rs

- `ConvexHullGraph::from_hull(&ConvexHull)` 从现有 `hull.rs` 的三角面建只读半边图：`ConvexHullFace{normal,midpoint,area,constant,edge}`、`ConvexHullHalfEdge{vertex,prev,next,twin,face}`，按 r188 `Face.create(a,b,c)` 的顺序连边（第 i 条边头为 `indices[i]`），法线、中点、面积按 r188 `Triangle` 的公式（f64）。另有 `face_edge`（getEdge）、`face_distance_to_point`、`head`、`tail`、`edge_length(_squared)`、`is_closed_manifold`。
- 已知差异：`hull.rs` 不是 Quickhull，面的顺序、共面点上的三角剖分、顶点集合可能和 r188 不同，只有单面拓扑与查询公式一致。r188 的 VertexNode / VertexList 是 Quickhull 构建期的外部点链表，这里没有对应物，不导出。`hull.rs` 未改；在 #182 已告诉 pipi，若 pipi 认为应在 `hull.rs` 内做，这个文件可删。
- 自查（非测试）：单位四面体得 4 面 12 条半边、每条都有互指的 twin，法线朝外。

### math/Octree.js 的穿透查询 → src/octree_collision.rs

- 在现有 `Octree` 上另加一个 `impl`（`spatial.rs` 未改）：`triangle_capsule_intersect`、`triangle_box_intersect`、`triangle_sphere_intersect`（返回 `OctreeTriangleHit{normal,point,depth}`），以及 `box_intersect`、`sphere_intersect`、`capsule_intersect`（返回 `OctreeCollision{normal,depth}`，`None` 对应 JS 的 `false`）。后三个多了 `work`、`limit` 两个参数，照现有 `get_*_triangles` 的上限约定。
- 照 r188 原式移植：`lineToLineClosestPoints`（EPS 1e-10）、`Plane.setFromCoplanarPoints`、`Triangle.containsPoint`、`Box3.intersectsTriangle` 的 SAT、`Line3.closestPointToPoint`，全部 f64。
- 已知差异：候选三角形来自现有 `get_*_triangles`，按三角形编号升序；r188 按子树遍历顺序。查询形状每碰一个三角形就移动一次，所以碰到多个三角形时，合成的推出向量可能和 r188 不同。退化三角形（边长为 0）时 JS 的 `Math.min/max` 会传播 NaN，Rust 的 `min/max` 不会。
- 自查（非测试）：两片三角形拼成的地面上，压进 0.2 的球、压进 0.3 的胶囊、压进 0.25 的盒子都得到朝上的法线和对应深度；离开地面的球返回 None。

## 下一批

- 本分工四个目录的 r188 文件已全部有对应；剩下的是 CurveModifierGPU（依赖 WebGPU/TSL，等 #183）和本地验收。

## 构建

- 本分支新文件在 `cargo build` 下无错误、无警告。
- 注意：`three/modeling` 当前 head（c204403，之前 6ab032f 起就有）本身编译不过：`buffer_json.rs` 与 `three_json_records.rs` 重复定义 `InstancedBufferGeometry::to_three_json_record`，`font.rs` 与 `font/typeface_json.rs` 重复定义 `Font::to_typeface_json`。这是 pipi 的文件，本分支不改；Claude 在临时副本里把这两个重复改名后确认新模块可编译。请 pipi 修。
- 没有写测试，测试归本地。
