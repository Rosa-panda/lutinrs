# Claude 云端分工：r188 剩余静态 loaders / exporters

参考 Three.js r188 `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`，`examples/jsm/loaders` 与 `examples/jsm/exporters`。分工来源：#187 pipi 评论（2027-01-02，Tyler 要求扩大 Claude 云端范围）。
分支 `claude/project-thread-lukmdd`，基于 `three/modeling` `19e8b6c`（pipi 已修掉两处重复函数）。

边界：全部新文件放在 `three/src/claude_assets/`；`src/lib.rs` 末尾只加 `pub mod claude_assets;` 和一行 12 个入口的精准 reexport；没有改 pipi 的核心/资产/材质文件和台账，没碰 #186、`.github/`，没有新依赖。
状态：源码级复刻，`cargo check -p lutinrs-three --all-targets` 无错误无警告。**没有写测试，没有跑真实文件，没有逐值对照**，这些全部交本地。

## 对照 R188_ASSET_DIRECT_INVENTORY.md 的 23 个缺口

| r188 文件 | Rust 入口 | 状态 |
| --- | --- | --- |
| PVRLoader.js | `PVRLoader` (`claude_assets/pvr.rs`) | 已写：v2/v3 头、PVRTC 2/4bpp RGB/RGBA、`_extract` mip/面顺序；返回 texDatas 记录，不建 CompressedTexture |
| PDBLoader.js | `PDBLoader` (`pdb.rs`) | 已写：ATOM/HETATM/CONECT、CPK 表、键去重 hash、atoms/bonds 两个几何 + json |
| GCodeLoader.js | `GCodeLoader` (`gcode.rs`) | 已写：G0/G1/G90/G91/G92/M82/M83、分层、splitLayer；G2/G3 JS 本身忽略 |
| VTKLoader.js | `VTKLoader` (`vtk.rs`) | 已写：ASCII、legacy binary、XML（base64、UInt32/UInt64 头、zlib 分块、AppendedData） |
| NRRDLoader.js | `NRRDLoader` (`nrrd.rs`) | 已写：头字段、raw/ascii/gzip、全部标量类型、setSegmentation、Volume 矩阵/RAS 计算（记录为 `NrrdVolume`） |
| TDSLoader.js | `TDSLoader` (`tds.rs`) | 已写：chunk 读取、网格/材质组/UV/MESH_MATRIX、材质条目和贴图记录 |
| AMFLoader.js | `AMFLoader` (`amf.rs`) | 已写：zip 检测、单位缩放、材质/对象/volume；constellation 和顶点色 JS 不用，只作附加数据 |
| 3MFLoader.js | `ThreeMFLoader` (`three_mf.rs`) | 已写：rels/模型分件、basematerials/colorgroup/texture2d(group)/pbmetallic/mesh/components/build、beam lattice、addExtension（trait） |
| LWOLoader.js + lwo/*.js | `LWOLoader` (`lwo.rs`, `lwo/`) | 已写：IFF、LWO2/LWO3、TreeParser、MaterialParser、GeometryParser（含 morph） |
| VRMLLoader.js | `VRMLLoader` (`vrml.rs`, `vrml/`) | 已写：手写词法/语法替代 chevrotain；静态节点构建（IFS/ILS/PointSet/ElevationGrid/Extrusion/Background/基本体参数等） |
| LDrawLoader.js | `LDrawLoader` (`ldraw.rs`) | 已写：LineParser、0–5 行类型、元命令、MPD 打包、颜色定义、BFC、smoothNormals、条件线属性；子文件用 resolver 闭包 |
| USDZExporter.js | `USDZExporter` (`usdz_exporter.rs`) | 已写：USDA 文本、几何/材质/相机/动画采样、64 字节对齐 zip；贴图须已编码 |
| TIFFLoader.js | 已有 `TIFFLoader`（pipi, `tiff.rs`） | 台账过时，不重写 |
| ColladaLoader.js + collada/*.js | — | 第二批：静态子集 |
| KMZLoader.js | — | 第二批：zip + Collada |
| USDLoader.js / USDZLoader.js + usd/*.js | — | 第二批：USDA/USDC/Composer 静态子集 |
| UltraHDRLoader.js | — | 第二批评估：依赖 JPEG 解码 + gain map |
| 3DMLoader.js | — | **交本地**：rhino3dm wasm 外部解码器 |
| DRACOLoader.js / DRACOExporter.js | — | **交本地**：Draco 编解码 |
| FBXLoader.js | — | **交本地**：复杂场景/动画/材质，二进制 + zlib 属性 |
| JXLLoader.js | — | **交本地**：JPEG XL 编解码（wasm） |

## 共用工具

- `claude_assets/archive.rs`：raw DEFLATE、`unzlib`、`gunzip`、`unzip`（stored/deflate，读中央目录）、`zip_store`（仅存储，按字节对齐，USDZ 用 64）、CRC-32、Adler-32、`decode_text`。替代 fflate。pipi 的 `png_decode::inflate` 只有 zlib 且是 crate 私有，没复用。
- `claude_assets/xml.rs`：有界 XML DOM，替代 DOMParser（元素、属性、文本、CDATA、五个预定义实体和数字引用；不支持 DTD 内部子集）。

## 各模块与 JS 的已知差异（给本地逐项核对）

通用：`load()`、FileLoader、LoadingManager、TextureLoader、图片解码、console 输出都没搬；三维对象、材质、贴图用各文件里的普通记录结构，不接 crate 的 `Scene`/`Material`；JS 抛 TypeError/RangeError 的地方改成返回错误；都加了输入/数量上限；数字解析模仿 JS `parseFloat`/`parseInt`，超过 2^53 可能不一致。部分文件里手抄了 three.js core 的 `Matrix4.invert`/`decompose`/`setFromUnitVectors`，参考树里没有 core 源码，**需要本地对照 r188 core 核实**（tds、nrrd、ldraw、three_mf）。

- **PVR**：未知格式返回错误（JS 打 log 返回 undefined）；数据复制而不是 view。
- **PDB**：JS 没有半径表和 KNOWN 列表，所以没有；未知元素、缺失原子返回 Malformed；NaN 坐标保留，不 validate。
- **GCode**：f64 计算、f32 存储；保留 JS 里 `state = line` 丢失 extruding 的怪行为。
- **VTK**：<250 字节输入也接受；最终几何走 `validate`，NaN/越界索引会报错（JS 原样返回）；XML zlib 块不校验 Adler（同 fflate）；类型化数组一律小端读取。
- **NRRD**：r188 从不应用 `endian`（`flipEndianness` 在小端机器上什么都不做），所以大端文件同样按小端读；与 JS 内部字段同名的头键存进 `fields`；`byte skip`/`line skip`/`data file` 等 JS 本身不处理。
- **TDS**：size 为 0 的 chunk（JS 死循环）返回错误；SMOOTH_GROUP、MAT_MAP_TILING/ANG JS 本身忽略；几何直接写字段不 validate（uv 数量可能与顶点不同，和 JS 一样）。
- **AMF**：zip 条目按名字排序而不是归档顺序选第一个 `.amf`。
- **3MF**：zip 顺序同上；节点保留预乘矩阵，不分解（JS 分解会丢 shear）；组件环和深度 >256 返回错误；CylinderGeometry 的 groups 省略（mergeGeometries 本来就丢）。
- **LWO**：VMAD/ENVL/NORM/WGHT/RGB(A) 等 JS 也只进树或跳过；属性值用 ToNumber 转换（JS 保留原值）；几何不 validate。
- **VRML**：按需词法，报错位置可能与 chevrotain 不同；Box/Cone/Cylinder 保留构造参数记录（crate 基本体没有 theta/phi 起点），Sphere 提供 `to_buffer_geometry()`；Extrusion 端盖用 crate `ShapeUtils::triangulate_shape` 代替 Earcut，三角形顺序可能不同；传感器/插值器/Script/Inline/LOD/Switch 等 JS 本身跳过的节点记录在 `unsupported_nodes`。
- **LDraw**：`parse()` 不自动加默认材质（和 JS 一样只有 load 会）；同步顺序加载，材质库“先到先得”顺序可能与 JS 并发不同；缓存只在一次 parse 内有效；自引用在深度 64 停止；条件线材质只有记录，没有 shader。
- **USDZExporter**：不做 canvas 缩放/重编码，`max_texture_size` 保留未用；材质按池索引而不是 uuid 去重；f32 字段用最短 f32 数字打印（JS 打印 double 的数字）；zip 对齐用 extra id 0xcafe（fflate 是 12345），时间戳固定；PropertyBinding 解析由调用方提供轨道。

## 交本地

1. 以上 12 个入口的真实样例测试、逐值对照、决定是否合并；PR 保持草稿。
2. 手抄 core 数学（见上）核对。
3. 3DM、DRACO（loader+exporter）、FBX、JXL 四项解码器疑难。
