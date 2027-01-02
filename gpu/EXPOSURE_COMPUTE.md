# HDR 亮度统计与曝光 compute

台账负责人：Claude（云端）。只有源码：未在 Vulkan/Metal 设备上运行，也未跑 SPIR-V 校验器。原生验收（spirv-val、MSL 编译、两次 dispatch、与 CPU 参考的数值对比）归本地。

文件：`gpu/src/exposure_compute.rs`。未在 `lib.rs` 声明；GPU 工作线对接时加 `pub mod exposure_compute;` 和原生 dispatch。

## 是什么

`ExposureConfig::new(format, tile, bins)`：
- 格式：`Rgba32Float`（16 字节/像素）或 `Rgba16Float`（8 字节/像素，`r | g<<16`、`b | a<<16`）；
- tile：8×8 或 16×16；
- 直方图：16 或 32 个 bin。

每个配置生成两个固定 kernel，各有 SPIR-V 1.0（GLCompute）和 MSL：

1. `gpu_exposure_tiles`：workgroup 64，每个调用处理一个 tile。用有界循环扫 tile 内的像素（图像边缘的 tile 只算图内像素），在函数私有数组里统计 log2 亮度直方图，再写到该 tile 的固定 slot 区间。
2. `gpu_exposure_reduce`：只派发 1 个 workgroup，大小等于 `slots`。第 k 个调用把所有 tile 的第 k 个 slot 加起来，写入 shared 内存和 Stats；barrier 之后，0 号调用计算百分位窗口内的几何平均亮度和目标曝光。

不接外部图像或屏幕捕获，不接受任意地址或通用 shader，不自动录制命令。两次 dispatch 之间的 storage barrier 由适配层插入。

### 语义

- 亮度 `L = dot(max(rgb, 0), coeff)`，alpha 忽略。`coeff` 由调用方传入工作色彩空间的系数，默认用 r188 `ColorManagement` 的 Rec.709 `REC709_LUMINANCE = [0.2126, 0.7152, 0.0722]`。
- slot 分配：
  - `t = (log2(L) − min_log2) · bins / (max_log2 − min_log2)`；
  - `t < 0` 进 under 槽，包括 `L = 0`（log2 为 −inf）和负分量被钳为 0 的情况；
  - `t ≥ bins` 进 over 槽；
  - 否则进 `1 + min(floor(t), bins−1)`；
  - rgb 任一分量为 NaN/Inf 时进 invalid 槽。
- 统计：
  - valid 为 under、各 bin、over 三类槽的像素总数；
  - 窗口为 `[low·valid, high·valid]`，按槽顺序累积，用每个槽落在窗口内的权重乘以该槽的 log2 代表值（under 取 `min_log2`，over 取 `max_log2`，bin i 取 `min + (i+0.5)·step`），求加权平均 `mean_log2`；
  - `exposure = clamp(key / 2^mean_log2, min_exposure, max_exposure)`，这个值就是 r188 tone mapping 里乘在线性颜色上的 `toneMappingExposure`；
  - 窗口权重为 0（例如没有有效像素）时写 fallback exposure，两个均值写 0，并置 `STATS_FALLBACK` 标志。

CPU 参考：`pixel_slot`、`tile_counts_reference`、`reduce_reference`，运算顺序与 kernel 一致。辅助：`pack_params`、`pack_pixels`、`unpack_pixels`、`unpack_stats`，以及不依赖第三方库的 `f32_to_f16`（就近舍入到偶数）和 `f16_to_f32`。

## 绑定

两个 kernel 共用 set 0。Vulkan 用 binding n，Metal 用 `[[buffer(n)]]`。

| n | 角色 | 类型 | 内容 | 字节数 |
|---|---|---|---|---|
| 0 | Params | uniform（`Block`，std140） | 见下 | 80 |
| 1 | Pixels | 只读 storage（仅 tile kernel） | `vec4` 或 `uvec2`，行优先 | w·h·(16 或 8) |
| 2 | TileCounts | tile kernel 写，reduce kernel 读 | `u32[tiles·slots]` | tiles·slots·4 |
| 3 | Stats | 写 storage（仅 reduce kernel） | `u32[slots + 8]` | (slots+8)·4 |

- `slots = bins + 3`，依次是 under、bins、over、invalid。
- Stats 布局：前 `slots` 个字是各槽总数；之后依次为 `mean_log2`、`mean_luminance`、`exposure`、`window_weight`（以上为 f32 位模式），`valid`、`invalid`、`flags`，最后一个字为 0。
- Params 布局：
  - `uvec4 size` @0：w、h、tiles_x、tiles_y；
  - `vec4 range` @16：min、max、bins/(max−min)、0；
  - `vec4 luminance` @32；
  - `vec4 exposure` @48：low、high、key、fallback；
  - `vec4 bounds` @64：min_exp、max_exp、(max−min)/bins、0。

## 边界

- `ExposureParams::validate` 要求：
  - 宽高在 1..4096；
  - 所有参数有限，且 −64 ≤ min < max ≤ 64；
  - 亮度系数非负，和在 (0, 1]；
  - 0 ≤ low < high ≤ 1；
  - key > 0，0 < min_exp ≤ max_exp，fallback 在 [min_exp, max_exp] 内。
- `tile_dispatch_groups = ceil(tiles / 64)`，最多 4096 组；`reduce_dispatch_groups = [1, 1, 1]`；`required_bytes` 给出各角色的精确长度；`validate_buffers` 检查每个角色都存在、用途正确、长度足够。
- SPIR-V 侧的 kernel 守卫：
  - tile kernel 要求宽高 ≤ 4096、tiles_x 和 tiles_y ≤ ceil(4096/tile)、调用号 < tiles、`w·h ≤ OpArrayLength(Pixels)`、`tiles·slots ≤ OpArrayLength(TileCounts)`。乘积都小于 2^25，不会溢出。
  - reduce kernel 用同样的 tile 上限和两个长度检查算出 `ok`；`ok` 在整个 workgroup 内是一致的，所以 barrier 放在所有分支之外。
- 计数上限：单个槽最多 4096² = 2^24 个像素，u32 不会溢出，转成 f32 也是精确的。
- MSL 没有运行时长度，只检查宽高和 tile 上限，依赖调用方先用同一组参数调 `validate_buffers`。
- 原生适配层仍需检查设备归属和描述符类型，确认 TileCounts 不与 Pixels 或 Stats 别名，确认 reduce kernel 恰好派发 1 个 `slots` 大小的 workgroup，并在两次 dispatch 之间插入 storage 写→读 barrier。

## 未支持

- 直接读采样纹理或存储图像（只接受应用自己的 buffer）、sRGB 编码输入、RGB 以外的通道。
- 时间上的曝光自适应、平滑或眼睛适应（应用拿 `exposure` 自己插值）。
- 中心加权或遮罩加权测光、局部曝光或局部色调映射、bloom。
- 间接 dispatch 或把曝光直接写回渲染 uniform。
- 多图像批处理、超过 4096 的图像、tile 内共享原子。

## 待本地验证

- 8 种配置（2 格式 × 2 tile × 2 bins）各自的两个 module 都跑 `spirv-val --target-env vulkan1.1`。重点：
  - Function 存储的直方图数组用动态下标访问；
  - `OpConstantNull` 数组初值；
  - Workgroup 数组加 `OpControlBarrier(Workgroup, Workgroup, AcquireRelease | WorkgroupMemory)`；
  - 嵌套结构化循环。
- 在 macOS/iOS 编译两个 MSL kernel。invalid 和 under 的判定依赖 `isnan`/`isinf` 和 `log2(0) = -inf`，需关闭 fast math（`mathMode = .safe`）；Vulkan 驱动对 `OpIsNan/OpIsInf` 的行为也要实测。
- 原生两次 dispatch 的结果与 `tile_counts_reference` 和 `reduce_reference` 对比。bin 边界附近可能因 dot 或 log2 的精度差一格，均值和曝光可能差几个 ulp。
- Rgba16Float 输入：确认 `UnpackHalf2x16` 和 `as_type<half2>` 的通道顺序与 `pack_pixels` 一致（低 16 位为 r 或 b）。
- 把得到的 `exposure` 填进 r188 风格的 tone mapping 做一次目视检查。
