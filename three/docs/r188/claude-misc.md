# Claude 云端分工：r188 misc / objects / utils 纯数据部分

参考 Three.js r188 `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`，`examples/jsm/{misc,objects,utils}`。接在 `claude-assets.md` 之后，同一分支 `claude/project-thread-lukmdd`、同一草稿 PR #188。
选择依据：`ordinary-addons.md` 里这几个目录标为“本地专项”或“未审”、且是纯 CPU 数据算法的文件。geometries、modifiers、math 归 #187（另一条 Claude 分支），没有碰；“部分”和“后续门控”行没有碰；helpers、lighting 里剩下的全是渲染器/GPU/动画门控，没有可做的纯数据部分。

边界：新文件全在 `three/src/claude_misc/`；`src/lib.rs` 只加 `pub mod claude_misc;` 和一行 reexport；没改 pipi 的文件和台账（`ordinary-addons.md` 的状态请 pipi 或本地按这里更新）。`cargo check -p lutinrs-three --all-targets` 无错误无警告。**没有写测试，没有跑，没有逐值对照**，全部交本地。

## 对照表

| r188 文件 | Rust 入口 | 状态 |
|---|---|---|
| objects/MarchingCubes.js | `MarchingCubes` (`marching_cubes.rs` + `marching_cubes/tables.rs`) | 已写：r188 新版索引式网格器（`_packSlice`/`_polygonizeCell`/`_emitEdge` 等；r188 已没有旧的 `polygonize`/`posnormtriv`），addBall/addPlane/blur/setCell/getCell/reset/update |
| misc/RollerCoaster.js | `RollerCoasterGeometry`、`RollerCoasterLiftersGeometry`、`RollerCoasterShadowGeometry`、`SkyGeometry`、`TreesGeometry` (`roller_coaster.rs`) | 已写：曲线用 trait `RollerCoasterCurve`，crate 曲线可用 `CrateCurve3` 接入；Trees 自带 r188 风格单射线 raycast |
| misc/TubePainter.js | `TubePainter` (`tube_painter.rs`) | 已写：全部 CPU 部分（端帽、RMF、stroke、更新区间） |
| objects/GroundedSkybox.js | `GroundedSkybox` (`grounded_skybox.rs`) | 已写：几何与地面投影；贴图/材质只留记录 |
| misc/ConvexObjectBreaker.js | `ConvexObjectBreaker` (`convex_object_breaker.rs`) | 已写：prepare/subdivideByImpact/cutByPlane 和静态变换 |
| misc/TileCreasedNormalsPlugin.js | `TileCreasedNormalsPlugin` (`tile_creased_normals.rs`) | 已写：几何部分，`compute_creased_normals` 照 JS 逐句搬（和 crate `to_creased_normals` 行为不同，所以没复用） |
| utils/LDrawUtils.js | `LDrawUtils::merge_object` (`ldraw_utils.rs`) | 已写：基于 `claude_assets::ldraw` 的记录类型 |
| utils/unwrapUVs.js + libs/potpack | `unwrap_uvs` (`unwrap_uvs.rs` + `unwrap_uvs/potpack.rs`) | 已写：图表生长、LSCM、打包、校验循环全部函数 |
| misc/Sculptor.js、SculptorMesh.js、SculptorTools.js、SculptorUtils.js | `Sculptor` (`sculptor.rs` + `sculptor/{mesh,tools,utils}.rs`) | 已写：八叉树、细分/减面、9 种笔刷、对称、拾取；保留 SculptGL MIT 声明 |
| utils/MeshletGeometryUtils.js | — | 交本地：依赖 meshopt clusterizer/simplifier（wasm）和 TSL storage |

## 各模块与 JS 的已知差异（给本地核对）

通用：Mesh/Object3D/Material 都变成普通记录；f64 计算、f32 存储（同 JS typed array）；JS 抛错或写 NaN 的地方多数改为返回错误；加了数量/内存上限。多个文件各自手抄了 three.js core 数学（Matrix4.invert/compose/decompose、Quaternion、Ray 等），参考树里没有 core 源码，**需要本地对照 r188 core 核实**：roller_coaster、tube_painter、grounded_skybox、convex_object_breaker、ldraw_utils、unwrap_uvs、sculptor（sculptor 的 invert 是凭记忆写的）。

- **MarchingCubes**：索引统一用 `Vec<u32>`，JS 用 Uint16Array 时按 16 位截断存；模块级 scratch 改为每实例；`getCell`/`setCell` 越界返回 None/忽略；颜色参数用 `BallColor` 枚举；字段和 maxPolyCount 有上限。
- **RollerCoaster**：divisions 受 1677 万标量预算限制；非有限输出返回 `NonFinite`（JS 出 NaN 顶点）；Trees 的 raycast 没有包围体提前退出、morph、子节点、材质组；索引越界返回错误。
- **TubePainter**：超出 3M 浮点缓冲的写入逐个丢弃（同 typed array），drawRange 仍可超出；更新区间裁到缓冲长度；颜色用 crate 线性 `Color`；结构体约 36MB，clone 开销大。
- **GroundedSkybox**：手抄 r188 `SphereGeometry`（crate 的索引顺序、极点 uv 与 r188 不同）；NaN/无穷参数拒绝（JS 的 `<= 0` 检查会放过 NaN）。
- **ConvexObjectBreaker**：碎块用 crate `ConvexGeometry` 而不是 Quickhull，三角形顺序和容差不同，先去重重复点，crate 拒绝的点集得到 None（JS 会出退化网格）；保留 r188 两处怪行为（法线按 `normals[a]+1` 读取、`transformTiedVectorInverse` 先旋转后减平移）；内部错误分支返回错误（JS 写拼错的字段名）；每次切割 16384 面、碎片 65536、递归 1024 上限。
- **TileCreasedNormals**：worker/promise/dispose 不搬；position 保留 `to_non_indexed` 结果（JS 重新包装并丢 normalized）；读取时应用 normalized。
- **LDrawUtils**：桶键用材质槽代替 uuid，按值复制的边材质可能分到不同桶，`Pending` 槽共享一个桶；越界材质索引、残缺元素返回错误；超过 1024 个几何分块合并（crate 限制）。
- **unwrapUVs**：层级改为扁平记录切片加预算好的 matrixWorld；SkinnedMesh 返回 Unsupported；Instanced/Batched 按 JS 跳过并记警告；额外校验选项；drawCount 不是 3 的倍数返回错误；console 文本放进 `messages`。
- **Sculptor**：EventDispatcher 改为事件队列 `take_events()`；相机矩阵、matrixWorld、屏幕矩形由调用方传入；八叉树用下标 arena；细分边键用元组 HashMap；输出几何是拷贝（JS 共享数组），超出 drawRange 的索引清零；规模上限 2^23 面/顶点，超出的细分步跳过。

## 交本地

1. 以上 9 项的真实样例测试、逐值对照、决定是否合并。
2. 手抄 core 数学核对（见上）。
3. MeshletGeometryUtils（meshopt 依赖）。
