# 实例可见性 compute（视锥裁剪 + LOD 选择）

台账负责人：Claude（云端）。只有源码：未在 Vulkan/Metal 设备上运行，也未跑 SPIR-V 校验器。原生验收（spirv-val、MSL 编译、dispatch、与 CPU 参考的数值对比）归本地。

文件：`gpu/src/visibility_compute.rs`。未在 `lib.rs` 声明；由 GPU 工作线在对接时加 `pub mod visibility_compute;` 和原生 dispatch。

## 是什么

每个 `VisibilityConfig` 生成一个固定、类型化的 kernel `gpu_visibility`：

- SPIR-V 1.0，`GLCompute`，`LocalSize(workgroup_size,1,1)`，只用 `Shader` capability 和 `GLSL.std.450` 的 `Sqrt`；
- MSL `kernel void gpu_visibility(...)`。

不接受调用方源码、表达式或地址。只为每个实例写一个 `u32` 记录；不做压缩、计数、间接 draw 或自动 draw count。不复用也不重复 `shader.rs` 的 map/zip 或 shader graph，也不碰 #189。

`VisibilityConfig::new(lod_levels, separate_lod_origin, hysteresis, workgroup_size)`：

- `lod_levels` 0..8；0 或 1 表示不选 LOD（恒为 0）；
- `separate_lod_origin`：LOD 距离从单独的每实例原点缓冲算，而不是包围球中心（three.js 用 LOD 对象的世界位置）；
- `hysteresis`：读取上一帧的记录，按层应用 hysteresis；
- 后两项都要求 `lod_levels >= 2`；`workgroup_size` 1..128。

## 语义（r188）

- `Frustum.intersectsSphere`：任一平面 `normal·center + constant < -radius` 即裁掉。kernel 用 `distance >= -radius` 计算“可见”，NaN 也按不可见处理。
- `LOD.update`（`transition = false`）：`distance = |camera − origin| / zoom`；从第 1 层起，只要 `distance >= distance_i` 就升到第 i 层，遇到第一个不满足就停。若第 i 层是上一帧选中的层，`distance_i -= distance_i * hysteresis_i`（对应 r188 中 `levels[i].object.visible` 为真的情况）。
- 无效实例：中心或半径非有限、半径为负，或 LOD 原点非有限。记录为 `RECORD_INVALID`（bit1），不可见，LOD 为 0。

CPU 辅助：
- `frustum_planes(m, ClipSpace, reversed_depth)` 对应 r188 `Frustum.setFromProjectionMatrix`，含 WebGL/WebGPU 深度和 reversed depth；
- `world_sphere(center, radius, matrix)` 对应 `Sphere.applyMatrix4` 和 `getMaxScaleOnAxis`；
- `visibility_reference(...)` 与 kernel 运算顺序相同。

## 记录格式（每实例一个 u32）

| 位 | 含义 |
|---|---|
| 0 | 可见（`RECORD_VISIBLE`） |
| 1 | 输入无效（`RECORD_INVALID`） |
| 8..15 | 选中的 LOD 层（`record_lod`） |

开 hysteresis 时，上一帧的记录缓冲作为 `Previous` 输入；应用需在两块记录缓冲间乒乓，`Records` 不能与 `Previous` 别名。

## 绑定

Vulkan set 0 binding n；Metal `[[buffer(n)]]`。编号固定，配置不用的角色不绑定。

| n | 角色 | 类型 | 元素 | 字节数 |
|---|---|---|---|---|
| 0 | Params | uniform（`Block`，std140） | 见下 | 192 |
| 1 | Spheres | 只读 storage | `vec4`（世界空间中心 xyz，半径 w） | 16·N |
| 2 | LodOrigins | 只读 storage | `vec4`（世界空间原点 xyz） | 16·N |
| 3 | Previous | 只读 storage | `u32` 记录 | 4·N |
| 4 | Records | 写 storage | `u32` 记录 | 4·N |

Params 布局：`vec4 planes[6]` @0；`vec4 camera` @96（xyz 位置，w 为 zoom）；`vec4 lod_distance[2]` @112；`vec4 lod_hysteresis[2]` @144（第 i 层在平铺后的第 i−1 个 lane）；`uvec4 counts` @176（x 为实例数）。`pack_params` 按此输出字节。

## 边界

- `VisibilityParams::validate`：1 ≤ N ≤ 2^22；六个平面有限且法线长度为 1 ± 1e-3。开 LOD 时还要求相机位置有限、zoom > 0、距离有限且非负非递减；开 hysteresis 时每层值在 0..1。
- `dispatch_groups`：`[ceil(N / workgroup), 1, 1]`，最多 65 535 组。
- `validate_buffers`：用到的角色都要有、不用的不能给；用途 `UNIFORM`/`STORAGE`；每个范围覆盖 `required_bytes`。
- SPIR-V kernel：只有 `index < N`、`N ≤ 2^22`，且 `index` 小于每个 storage 缓冲的 `OpArrayLength` 时才访问。
- MSL kernel：Metal 没有运行时长度，只检查 `gid < N` 和 `N ≤ 2^22`，依赖调用方先用同样的计数调用 `validate_buffers`。

原生适配层仍需检查设备归属、描述符类型（uniform 或 storage buffer），以及 `Records` 与 `Previous` 是否别名。

## 未支持

- AABB/OBB 包围盒、遮挡剔除（Hi-Z）、子视锥/阴影级联、多相机。
- LOD `transition = true` 的淡入带（r188 `_transitionProgress`）。
- 根据记录压缩可见实例列表、生成间接参数或 draw count。
- 按矩阵在 GPU 上计算世界包围球（由 CPU 的 `world_sphere` 做）。

## 待本地验证

- 每种配置（lod 0/1/2/5/8 × origin × hysteresis）跑 `spirv-val --target-env vulkan1.1`。
- 在 macOS/iOS 编译 MSL。注意：Metal 默认 fast math 可能把 `isfinite` 优化掉，无效实例判定依赖关闭 fast math（`MTLCompileOptions.mathMode = .safe`）；Vulkan 驱动对 `OpIsNan/OpIsInf` 的处理也要实测。
- 与 `visibility_reference` 对比；靠近平面或 LOD 阈值的实例可能因驱动 FMA 或重排差一个 ulp。
- 必要时在真实 three.js 场景对照 r188 的 LOD hysteresis 行为。
