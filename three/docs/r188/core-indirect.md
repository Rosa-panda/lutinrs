# Core 第二轮：间接定义、同文件额外导出与跨类声明

参照 r188 `ef8cc6431ec0caea30aa9326dcf5d55d83f77391`，Rust 检查基线 `0141c397602bee85fe8122a47fbeed1482fd78c4`（本次新方法另见同一提交）。固定 Git tree 的 72 个 core/objects/cameras/lights/materials/scenes 源文件（71 个直接类文件 + Materials.js 导出 barrel）静态核对了 `Object.defineProperty/Properties`、直接 prototype 赋值、类与导出声明、静态声明和实际 dispatchEvent 调用；此为既有 [1071 直接符号](core-scene.md) 的补充，而非重计或全行为兼容证据。不执行源码、无新增测试。

## 间接公开字段

| source | r188 symbol | Rust 对应 | 状态及差异 |
|---|---|---|---|
| BufferAttribute.js:56 | BufferAttribute.id | native owned BufferAttribute | 部分：无全局自动递增身份；无意义的字段不添加 |
| BufferGeometry.js:75 | BufferGeometry.id | native owned BufferGeometryData / BufferGeometry | 部分：同上 |
| Object3D.js:100 | Object3D.id | arena.rs NodeId | 已在直接表列为部分（稳定 generational handle） |
| Object3D.js:171 | Object3D.position / rotation / quaternion / scale | scene.rs Object3D TRS | 已在直接表列为部分：native 不做 JS 引用与同步 setter |
| Object3D.js:225 | Object3D.modelViewMatrix | arena.rs ArenaWorldSnapshot::model_view_matrix | 部分：显式 world-to-view × world，按查询返回，历史 snapshot 无渲染缓存 |
| Object3D.js:234 | Object3D.normalMatrix | arena.rs ArenaWorldSnapshot::normal_matrix | 部分：既有 checked model-view inverse transpose，奇异矩阵报错，无 renderer 缓存 |
| LOD.js:72 | LOD.levels | objects.rs Lod::levels + children / LodLevel | 部分：native 分离 level metadata 与 owned children，实际选择/过渡另见直接表 |
| UniformsGroup.js:40 | UniformsGroup.id | runtime.rs UniformsGroup | 部分：native owned group/version，不构造 JS 全局 id 或 GPU 生命周期 |
| Material.js:44 | Material.id | materials.rs MeshStandardMaterial / MaterialOptions | 部分：native ownership/外部 JSON record id，不构造 JS 全局 id |
| Object3D.js:1719–1759 | DEFAULT_MATRIX_AUTO_UPDATE / DEFAULT_MATRIX_WORLD_AUTO_UPDATE static get + set | Object3D::matrix_auto_update / SceneArena snapshots | 部分：r188 已废弃全局可变默认，Rust 逐对象默认或明确 caller-owned world override，不加全局状态 |
| Object3D.js:1770 | DEFAULT_UP | Object3D 默认 Vector3::Y / Light 默认位置 | 部分：native 固定默认，可逐对象设置，不增加全局变量 |
| Light.js:18–20 | Light.registerNode / prototype._lightNode | — | 后续门控：TSL renderer registration，直接表已有 registerNode，不执行节点注册 |

## BufferAttribute.js 同文件额外公开类

| upstream constructor line | actual export | native attributes.rs | 状态 |
|---|---|---|---|
| 735 | `Int8BufferAttribute` | `Int8BufferAttribute=BufferAttribute<i8>` | 部分：native typed constructor；Rust 接受已有指定标量类型，不做 JS TypedArray constructor coercion；基类方法见直接表 |
| 758 | `Uint8BufferAttribute` | `Uint8BufferAttribute=BufferAttribute<u8>` | 部分：native typed constructor；Rust 接受已有指定标量类型，不做 JS TypedArray constructor coercion；基类方法见直接表 |
| 781 | `Uint8ClampedBufferAttribute` | `Uint8ClampedBufferAttribute=BufferAttribute<Uint8Clamped>` | 部分：native typed constructor；native Uint8Clamped typed values，非 JS 任意 Array 输入的构造 coercion；基类方法见直接表 |
| 804 | `Int16BufferAttribute` | `Int16BufferAttribute=BufferAttribute<i16>` | 部分：native typed constructor；Rust 接受已有指定标量类型，不做 JS TypedArray constructor coercion；基类方法见直接表 |
| 827 | `Uint16BufferAttribute` | `Uint16BufferAttribute=BufferAttribute<u16>` | 部分：native typed constructor；Rust 接受已有指定标量类型，不做 JS TypedArray constructor coercion；基类方法见直接表 |
| 850 | `Int32BufferAttribute` | `Int32BufferAttribute=BufferAttribute<i32>` | 部分：native typed constructor；Rust 接受已有指定标量类型，不做 JS TypedArray constructor coercion；基类方法见直接表 |
| 873 | `Uint32BufferAttribute` | `Uint32BufferAttribute=BufferAttribute<u32>` | 部分：native typed constructor；Rust 接受已有指定标量类型，不做 JS TypedArray constructor coercion；基类方法见直接表 |
| 899 | `Float16BufferAttribute` | `Float16BufferAttribute=BufferAttribute<Float16>` | 部分：native typed constructor；r188 Float16Array 不可用时退回 Float32Array，此处为明确 Float16 实际存储，不静默替换；基类方法见直接表 |
| 934 | `Float32BufferAttribute` | `Float32BufferAttribute=BufferAttribute<f32>` | 部分：native typed constructor；Rust 接受已有指定标量类型，不做 JS TypedArray constructor coercion；基类方法见直接表 |

## 跨类声明边界

以下是 66 条真实 `class Child extends Base` 边；Rust 使用已有 owned structs、enum dispatch、组合与借用，并不拟实现 JS 原型链或动态类型系统。直接符号表已分类的子类仍保留原状态，不将继承边算作新的已实现功能。

- **core (18)**: `BufferAttribute → EventDispatcher`；`Int8BufferAttribute → BufferAttribute`；`Uint8BufferAttribute → BufferAttribute`；`Uint8ClampedBufferAttribute → BufferAttribute`；`Int16BufferAttribute → BufferAttribute`；`Uint16BufferAttribute → BufferAttribute`；`Int32BufferAttribute → BufferAttribute`；`Uint32BufferAttribute → BufferAttribute`；`Float16BufferAttribute → BufferAttribute`；`Float32BufferAttribute → BufferAttribute`；`BufferGeometry → EventDispatcher`；`InstancedBufferAttribute → BufferAttribute`；`InstancedBufferGeometry → BufferGeometry`；`InstancedInterleavedBuffer → InterleavedBuffer`；`Object3D → EventDispatcher`；`RenderTarget → EventDispatcher`；`RenderTarget3D → RenderTarget`；`UniformsGroup → EventDispatcher`。
- **objects (13)**: `BatchedMesh → Mesh`；`Bone → Object3D`；`ClippingGroup → Group`；`Group → Object3D`；`InstancedMesh → Mesh`；`LOD → Object3D`；`Line → Object3D`；`LineLoop → Line`；`LineSegments → Line`；`Mesh → Object3D`；`Points → Object3D`；`SkinnedMesh → Mesh`；`Sprite → Object3D`。
- **cameras (5)**: `ArrayCamera → PerspectiveCamera`；`Camera → Object3D`；`CubeCamera → Object3D`；`OrthographicCamera → Camera`；`PerspectiveCamera → Camera`。
- **lights (11)**: `AmbientLight → Light`；`DirectionalLight → Light`；`DirectionalLightShadow → LightShadow`；`HemisphereLight → Light`；`Light → Object3D`；`LightProbe → Light`；`PointLight → Light`；`PointLightShadow → LightShadow`；`RectAreaLight → Light`；`SpotLight → Light`；`SpotLightShadow → LightShadow`。
- **materials (18)**: `LineBasicMaterial → Material`；`LineDashedMaterial → LineBasicMaterial`；`Material → EventDispatcher`；`MeshBasicMaterial → Material`；`MeshDepthMaterial → Material`；`MeshDistanceMaterial → Material`；`MeshLambertMaterial → Material`；`MeshMatcapMaterial → Material`；`MeshNormalMaterial → Material`；`MeshPhongMaterial → Material`；`MeshPhysicalMaterial → MeshStandardMaterial`；`MeshStandardMaterial → Material`；`MeshToonMaterial → Material`；`PointsMaterial → Material`；`RawShaderMaterial → ShaderMaterial`；`ShaderMaterial → Material`；`ShadowMaterial → Material`；`SpriteMaterial → Material`。
- **scenes (1)**: `Scene → Object3D`。

实际还核到 BatchedMesh.js 内部非导出 MultiDrawRenderList，不是公共类；其内部批 draw list 的 GPU 资源计划仍由 renderer 阶段接续。71 个类文件的其余顶层普通独立类均已在直接表。`src/materials/Materials.js` 是实际 18 个 named export 的 barrel（ShadowMaterial、SpriteMaterial、RawShaderMaterial、ShaderMaterial、PointsMaterial、MeshPhysicalMaterial、MeshStandardMaterial、MeshPhongMaterial、MeshToonMaterial、MeshNormalMaterial、MeshLambertMaterial、MeshDepthMaterial、MeshDistanceMaterial、MeshBasicMaterial、MeshMatcapMaterial、LineDashedMaterial、LineBasicMaterial、Material）；对应类已逐符号核对，无新增独立 class。内部排序、交点、array key 与 visibility 等非导出 helper 不是额外公共入口。没有将私有函数或 JS 原型操作计为未实现 API。

### 事件及实际 dispatch 边界

- Object3D.js:31–61 / 797–846 / 924–927 实际 added/removed/childadded/childremoved；native SceneArena 有 insert/reparent/remove，但不自动 JS event listener lifecycle。Object3D.dispose 1706 同样不是 Rust Drop 的事件等价。通用 `runtime.rs EventDispatcher` 已有显式 listener/dispatch，完整 live callback integration 保持 partial，而不是新增空字段。
- BufferAttribute.js:697、BufferGeometry.js:1487、RenderTarget.js:510、UniformsGroup.js:133、Material.js:1242 实际 dispose dispatch：GPU 生命周期原表已门控；保留原界限。
- Scene.js:122 浏览器 devtools observe hook 非 native 公开建模功能，平台/调试工具适配不在当前静态范围。

本轮只新增实际可用的静态 model-view / normal matrix 查询。其他新增记录是经源码核对的具体 native 差异、已有类型/能力或后续阶段，未宣称完整兼容。