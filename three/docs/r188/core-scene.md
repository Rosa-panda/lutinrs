# Core / Scene / Objects / Camera / Lights / Materials 逐符号名录

参照固定 r188 源码文件的 class 声明中直接公开方法/访问器和显式属性赋值；继承成员见其基类。第一阶段静态核验：列入的未审项不等于缺失；构造器内部 Object.defineProperties、导出辅助函数及间接定义仍待逐文件补全。类型辨别 flags 不是自动判定实现。

核验补充：BatchedMesh 文件内 MultiDrawRenderList.push/reset/index/pool/list 属于内部辅助类型，已从 BatchedMesh public symbol 表剔除；不是 public API 缺项。
每一行的 Rust 文件均相对 `three/src/`。无运行验证声明。

## core

### [BufferAttribute](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/BufferAttribute.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `BufferAttribute.constructor` | `attributes.rs` / `BufferAttribute::new` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.onUploadCallback` | `—` / `—` | 后续门控 | GPU upload/binding/lifetime callbacks deferred |
| `BufferAttribute.needsUpdate` | `attributes.rs` / `BufferAttribute::mark_needs_update` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.setUsage` | `attributes.rs` / `BufferAttribute::set_usage` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.addUpdateRange` | `attributes.rs` / `BufferAttribute::add_update_range` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.clearUpdateRanges` | `attributes.rs` / `BufferAttribute::clear_update_ranges` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.copy` | `attributes.rs` / `BufferAttribute::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `BufferAttribute.copyAt` | `attributes.rs` / `BufferAttribute::copy_at` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.copyArray` | `attributes.rs` / `BufferAttribute::copy_array` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.applyMatrix3` | `attributes.rs` / `BufferAttribute::apply_matrix3` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.applyMatrix4` | `attributes.rs` / `BufferAttribute::apply_matrix4` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.applyNormalMatrix` | `attributes.rs` / `BufferAttribute::apply_normal_matrix` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.transformDirection` | `attributes.rs` / `BufferAttribute::transform_direction` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.set` | `attributes.rs` / `BufferAttribute::set` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.getComponent` | `attributes.rs` / `BufferAttribute::get_component` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.setComponent` | `attributes.rs` / `BufferAttribute::set_component` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.getX` | `attributes.rs` / `BufferAttribute::get_x` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.setX` | `attributes.rs` / `BufferAttribute::set_x` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.getY` | `attributes.rs` / `BufferAttribute::get_y` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.setY` | `attributes.rs` / `BufferAttribute::set_y` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.getZ` | `attributes.rs` / `BufferAttribute::get_z` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.setZ` | `attributes.rs` / `BufferAttribute::set_z` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.getW` | `attributes.rs` / `BufferAttribute::get_w` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.setW` | `attributes.rs` / `BufferAttribute::set_w` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.setXY` | `attributes.rs` / `BufferAttribute::set_xy` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.setXYZ` | `attributes.rs` / `BufferAttribute::set_xyz` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.setXYZW` | `attributes.rs` / `BufferAttribute::set_xyzw` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.onUpload` | `—` / `—` | 后续门控 | GPU upload/binding/lifetime callbacks deferred |
| `BufferAttribute.clone` | `attributes.rs` / `BufferAttribute::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `BufferAttribute.toJSON` | `three_json_records.rs` / `BufferAttribute<T>::to_three_json_record / AttributeData::to_three_json_record` | 已实现 | typed standalone JSON; raw storage and usage; update ranges not persisted |
| `BufferAttribute.dispose` | `—` / `—` | 后续门控 | GPU upload/binding/lifetime callbacks deferred |
| `BufferAttribute.isBufferAttribute` | `attributes.rs` / `BufferAttribute` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `BufferAttribute.name` | `attributes.rs` / `BufferAttribute::name` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.array` | `attributes.rs` / `BufferAttribute::array` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.itemSize` | `attributes.rs` / `BufferAttribute::item_size` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.count` | `attributes.rs` / `BufferAttribute::count` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.normalized` | `attributes.rs` / `BufferAttribute::normalized` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.usage` | `attributes.rs` / `BufferAttribute::usage` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.updateRanges` | `attributes.rs` / `BufferAttribute::update_ranges` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.gpuType` | `—` / `—` | 后续门控 | GPU upload/binding/lifetime callbacks deferred |
| `BufferAttribute.version` | `attributes.rs` / `BufferAttribute::version` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferAttribute.isFloat16BufferAttribute` | `attributes.rs` / `BufferAttribute<Float16> / AttributeData::F16` | 部分 | native typed variant |

### [BufferGeometry](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/BufferGeometry.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `BufferGeometry.constructor` | `attributes.rs` / `BufferGeometryData::new / BufferGeometry::new` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.getIndex` | `attributes.rs` / `BufferGeometryData::get_index` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.setIndex` | `attributes.rs` / `BufferGeometryData::set_index` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.setIndirect` | `—` / `—` | 后续门控 | renderer indirect GPU buffers/lifetime |
| `BufferGeometry.getIndirect` | `—` / `—` | 后续门控 | renderer indirect GPU buffers/lifetime |
| `BufferGeometry.getAttribute` | `attributes.rs` / `BufferGeometryData::get_attribute` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.setAttribute` | `attributes.rs` / `BufferGeometryData::set_attribute` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.deleteAttribute` | `attributes.rs` / `BufferGeometryData::delete_attribute` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.hasAttribute` | `attributes.rs` / `BufferGeometryData::has_attribute` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.addGroup` | `attributes.rs` / `BufferGeometryData::add_group` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.clearGroups` | `attributes.rs` / `BufferGeometryData::clear_groups` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.setDrawRange` | `attributes.rs` / `BufferGeometryData::set_draw_range` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.applyMatrix4` | `attributes.rs` / `BufferGeometryData::apply_matrix4` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.applyQuaternion` | `attributes.rs` / `BufferGeometryData::apply_quaternion` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.rotateX` | `attributes.rs` / `BufferGeometryData::rotate_x` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.rotateY` | `attributes.rs` / `BufferGeometryData::rotate_y` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.rotateZ` | `attributes.rs` / `BufferGeometryData::rotate_z` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.translate` | `attributes.rs` / `BufferGeometryData::translate` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.scale` | `attributes.rs` / `BufferGeometryData::scale` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.lookAt` | `attributes.rs` / `BufferGeometryData::look_at` | 本地专项 | camera/matrix orientation parity owned by local maintainer |
| `BufferGeometry.center` | `attributes.rs` / `BufferGeometryData::center` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.setFromPoints` | `attributes.rs` / `BufferGeometryData::set_from_points` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.computeBoundingBox` | `attributes.rs` / `BufferGeometryData::compute_bounding_box` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.computeBoundingSphere` | `attributes.rs` / `BufferGeometryData::compute_bounding_sphere` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.computeTangents` | `attributes.rs` / `BufferGeometryData::compute_tangents` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.computeVertexNormals` | `attributes.rs` / `BufferGeometryData::compute_vertex_normals` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.normalizeNormals` | `attributes.rs` / `BufferGeometryData::normalize_normals` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.toNonIndexed` | `attributes.rs` / `BufferGeometryData::to_non_indexed` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.toJSON` | `geometry_asset_record.rs` / `GeometryAssetRecord::to_three_json_record`; `three_json.rs` / `BufferGeometryData::to_three_json_record` | 部分 | static typed record with optional passive metadata; constructor metadata not retained |
| `BufferGeometry.clone` | `attributes.rs` / `BufferGeometry::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `BufferGeometry.copy` | `attributes.rs` / `BufferGeometry::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `BufferGeometry.dispose` | `—` / `—` | 后续门控 | renderer indirect GPU buffers/lifetime |
| `BufferGeometry.isBufferGeometry` | `attributes.rs` / `BufferGeometryData` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `BufferGeometry.uuid` | `geometry_asset_record.rs` / `GeometryAssetRecord::uuid`, `BufferGeometryData::to_three_json_record(uuid)` | 部分 | authored record optional UUID, runtime geometry still does not store UUID |
| `BufferGeometry.name` | `geometry_asset_record.rs` / `GeometryAssetRecord::name` | 部分 | authored static adapter retains name; runtime BufferGeometryData field unchanged |
| `BufferGeometry.type` | `attributes.rs` / `BufferGeometryData` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `BufferGeometry.index` | `attributes.rs` / `BufferGeometryData::index` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.indirect` | `—` / `—` | 后续门控 | renderer indirect GPU buffers/lifetime |
| `BufferGeometry.indirectOffset` | `—` / `—` | 后续门控 | renderer indirect GPU buffers/lifetime |
| `BufferGeometry.attributes` | `attributes.rs` / `BufferGeometryData::attributes` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.morphAttributes` | `attributes.rs` / `BufferGeometryData::morph_attributes` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.morphTargetsRelative` | `attributes.rs` / `BufferGeometryData::morph_targets_relative` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.groups` | `attributes.rs` / `BufferGeometryData::groups` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.boundingBox` | `attributes.rs` / `BufferGeometryData::compute_bounding_box` | 部分 | on-demand bounds, not cached mutable Three fields |
| `BufferGeometry.boundingSphere` | `geometry_asset_record.rs` / `GeometryAssetRecord::authored_bounding_sphere`; `attributes.rs` / `BufferGeometryData::compute_bounding_sphere` | 部分 | authored finite sphere passive; runtime computes actual bounds independently |
| `BufferGeometry.drawRange` | `attributes.rs` / `BufferGeometryData::draw_range` | 已实现 | 具体源码已核；本地运行待验 |
| `BufferGeometry.userData` | `geometry_asset_record.rs` / `GeometryAssetRecord::user_data` | 部分 | passive LocalJsonDocument static metadata; no new runtime geometry field |

### [Clock](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Clock.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Clock.constructor` | `runtime.rs` / `Clock::new` | 已实现 | 源码核对；本地运行待验 |
| `Clock.start` | `runtime.rs` / `Clock::start` | 已实现 | 源码核对；本地运行待验 |
| `Clock.stop` | `runtime.rs` / `Clock::stop` | 已实现 | 源码核对；本地运行待验 |
| `Clock.getElapsedTime` | `runtime.rs` / `Clock::get_elapsed_time` | 已实现 | 源码核对；本地运行待验 |
| `Clock.getDelta` | `runtime.rs` / `Clock::get_delta` | 已实现 | 源码核对；本地运行待验 |
| `Clock.autoStart` | `runtime.rs` / `Clock::auto_start` | 已实现 | 源码核对；本地运行待验 |
| `Clock.startTime` | `runtime.rs` / `Clock::running() / get_elapsed_time() / internal Instant` | 部分 | native 时间记录 |
| `Clock.oldTime` | `runtime.rs` / `Clock::running() / get_elapsed_time() / internal Instant` | 部分 | native 时间记录 |
| `Clock.elapsedTime` | `runtime.rs` / `Clock::running() / get_elapsed_time() / internal Instant` | 部分 | native 时间记录 |
| `Clock.running` | `runtime.rs` / `Clock::running() / get_elapsed_time() / internal Instant` | 部分 | native 时间记录 |

### [EventDispatcher](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/EventDispatcher.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `EventDispatcher.addEventListener` | `runtime.rs` / `EventDispatcher::add_event_listener` | 已实现 | 源码核对；本地运行待验 |
| `EventDispatcher.hasEventListener` | `runtime.rs` / `EventDispatcher::has_event_listener` | 已实现 | 源码核对；本地运行待验 |
| `EventDispatcher.removeEventListener` | `runtime.rs` / `EventDispatcher::remove_event_listener` | 已实现 | 源码核对；本地运行待验 |
| `EventDispatcher.dispatchEvent` | `runtime.rs` / `EventDispatcher::dispatch_event` | 已实现 | 源码核对；本地运行待验 |

### [GLBufferAttribute](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/GLBufferAttribute.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `GLBufferAttribute.constructor` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.needsUpdate` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.setBuffer` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.setType` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.setItemSize` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.setCount` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.isGLBufferAttribute` | `—` / `—` | 后续门控 | external GPU resource attribute deferred |
| `GLBufferAttribute.name` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.buffer` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.type` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.itemSize` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.elementSize` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.count` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.normalized` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |
| `GLBufferAttribute.version` | `—` / `—` | 后续门控 | GPU-owned external buffer attribute; backend stage |

### [InstancedBufferAttribute](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InstancedBufferAttribute.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `InstancedBufferAttribute.constructor` | `attributes.rs` / `InstancedBufferAttribute::new` | 已实现 | typed instance-rate descriptor |
| `InstancedBufferAttribute.copy` | `attributes.rs` / `InstancedBufferAttribute::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `InstancedBufferAttribute.toJSON` | `attributes.rs` / `InstancedBufferAttribute::attribute` | 部分 | ordinary underlying data can serialize, native instance-rate descriptor JSON still missing |
| `InstancedBufferAttribute.isInstancedBufferAttribute` | `attributes.rs` / `InstancedBufferAttribute` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `InstancedBufferAttribute.meshPerAttribute` | `attributes.rs` / `InstancedBufferAttribute::mesh_per_attribute` | 已实现 | typed instance-rate descriptor |

### [InstancedBufferGeometry](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InstancedBufferGeometry.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `InstancedBufferGeometry.constructor` | `attributes.rs` / `InstancedBufferGeometry::new` | 已实现 | 具体源码已核；本地运行待验 |
| `InstancedBufferGeometry.copy` | `attributes.rs` / `InstancedBufferGeometry::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `InstancedBufferGeometry.toJSON` | `three_json_records.rs` / `InstancedBufferGeometry::to_three_json_record` | 已实现 | static ordinary vertex-rate geometry + count/null; per-instance GPU attrs not serialized |
| `InstancedBufferGeometry.isInstancedBufferGeometry` | `attributes.rs` / `InstancedBufferGeometry` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `InstancedBufferGeometry.type` | `attributes.rs` / `InstancedBufferGeometry` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `InstancedBufferGeometry.instanceCount` | `attributes.rs` / `InstancedBufferGeometry::instance_count` | 已实现 | 具体源码已核；本地运行待验 |

### [InstancedInterleavedBuffer](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InstancedInterleavedBuffer.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `InstancedInterleavedBuffer.constructor` | `attributes.rs` / `InstancedInterleavedBuffer::new` | 已实现 | typed instance-rate descriptor |
| `InstancedInterleavedBuffer.copy` | `attributes.rs` / `InstancedInterleavedBuffer::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `InstancedInterleavedBuffer.clone` | `attributes.rs` / `InstancedInterleavedBuffer::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `InstancedInterleavedBuffer.toJSON` | `attributes.rs` / `InstancedInterleavedBuffer::buffer` | 部分 | ordinary underlying data can serialize, native instance-rate descriptor JSON still missing |
| `InstancedInterleavedBuffer.isInstancedInterleavedBuffer` | `attributes.rs` / `InstancedInterleavedBuffer` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `InstancedInterleavedBuffer.meshPerAttribute` | `attributes.rs` / `InstancedInterleavedBuffer::mesh_per_attribute` | 已实现 | typed instance-rate descriptor |

### [InterleavedBuffer](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InterleavedBuffer.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `InterleavedBuffer.constructor` | `attributes.rs` / `InterleavedBuffer::new` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.onUploadCallback` | `—` / `—` | 后续门控 | GPU upload callback |
| `InterleavedBuffer.needsUpdate` | `attributes.rs` / `InterleavedBuffer::mark_needs_update` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.setUsage` | `attributes.rs` / `InterleavedBuffer::set_usage` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.addUpdateRange` | `attributes.rs` / `InterleavedBuffer::add_update_range` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.clearUpdateRanges` | `attributes.rs` / `InterleavedBuffer::clear_update_ranges` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.copy` | `attributes.rs` / `InterleavedBuffer::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `InterleavedBuffer.copyAt` | `attributes.rs` / `InterleavedBuffer::copy_at` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.set` | `attributes.rs` / `InterleavedBuffer::set` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.clone` | `attributes.rs` / `InterleavedBuffer::Clone` | 部分 | native owned Clone; not mutable JS copy/source identity |
| `InterleavedBuffer.onUpload` | `—` / `—` | 后续门控 | GPU upload callback |
| `InterleavedBuffer.toJSON` | `loaders.rs / buffer_json.rs` / `BufferGeometryLoader::parse / decode_interleaved` | 部分 | geometry loader supports references + deinterleave; standalone shared-buffer table writer missing |
| `InterleavedBuffer.isInterleavedBuffer` | `attributes.rs` / `InterleavedBuffer` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `InterleavedBuffer.array` | `attributes.rs` / `InterleavedBuffer::array` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.stride` | `attributes.rs` / `InterleavedBuffer::stride` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.count` | `attributes.rs` / `InterleavedBuffer::count` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.usage` | `attributes.rs` / `InterleavedBuffer::usage` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.updateRanges` | `attributes.rs` / `InterleavedBuffer::update_ranges` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.version` | `attributes.rs` / `InterleavedBuffer::version` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBuffer.uuid` | `interleaved_asset_record.rs` / `InterleavedAssetRecord::uuid` | 部分 | caller-authored UUID remains attached to one actual shared owner; no auto-generated runtime ID or shared JSON graph |

### [InterleavedBufferAttribute](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/InterleavedBufferAttribute.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `InterleavedBufferAttribute.constructor` | `attributes.rs` / `InterleavedBuffer::attribute` | 部分 | native borrowed descriptor; explicit parent storage instead of JS object reference |
| `InterleavedBufferAttribute.count` | `attributes.rs` / `InterleavedBuffer::count` | 部分 | native borrowed descriptor; explicit parent storage instead of JS object reference |
| `InterleavedBufferAttribute.array` | `attributes.rs` / `InterleavedBuffer::array` | 部分 | native borrowed descriptor; explicit parent storage instead of JS object reference |
| `InterleavedBufferAttribute.needsUpdate` | `attributes.rs` / `InterleavedBuffer::mark_needs_update` | 部分 | native borrowed descriptor; explicit parent storage instead of JS object reference |
| `InterleavedBufferAttribute.applyMatrix4` | `attributes.rs` / `InterleavedBufferAttribute::apply_matrix4` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.applyNormalMatrix` | `attributes.rs` / `InterleavedBufferAttribute::apply_normal_matrix` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.transformDirection` | `attributes.rs` / `InterleavedBufferAttribute::transform_direction` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.getComponent` | `attributes.rs` / `InterleavedBufferAttribute::get_component` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.setComponent` | `attributes.rs` / `InterleavedBufferAttribute::set_component` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.setX` | `attributes.rs` / `InterleavedBufferAttribute::set_x` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.setY` | `attributes.rs` / `InterleavedBufferAttribute::set_y` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.setZ` | `attributes.rs` / `InterleavedBufferAttribute::set_z` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.setW` | `attributes.rs` / `InterleavedBufferAttribute::set_w` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.getX` | `attributes.rs` / `InterleavedBufferAttribute::get_x` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.getY` | `attributes.rs` / `InterleavedBufferAttribute::get_y` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.getZ` | `attributes.rs` / `InterleavedBufferAttribute::get_z` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.getW` | `attributes.rs` / `InterleavedBufferAttribute::get_w` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.setXY` | `attributes.rs` / `InterleavedBufferAttribute::set_xy` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.setXYZ` | `attributes.rs` / `InterleavedBufferAttribute::set_xyz` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.setXYZW` | `attributes.rs` / `InterleavedBufferAttribute::set_xyzw` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.clone` | `attributes.rs` / `InterleavedBufferAttribute::deinterleave` | 部分 | native descriptor Copy/deinterleave; original interleaved reference topology not cloned as JS |
| `InterleavedBufferAttribute.toJSON` | `loaders.rs / buffer_json.rs` / `BufferGeometryLoader::parse / decode_interleaved` | 部分 | shared input reference decoding, no shared-buffer table writer |
| `InterleavedBufferAttribute.isInterleavedBufferAttribute` | `attributes.rs` / `InterleavedBufferAttribute` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `InterleavedBufferAttribute.name` | `interleaved_asset_record.rs` / `InterleavedAssetRecord::display_name`, `set_display_name` | 部分 | display name independent of geometry attribute key, actual shared get/set and named packed extraction |
| `InterleavedBufferAttribute.data` | `attributes.rs` / `explicit InterleavedBuffer argument` | 部分 | native borrowed descriptor; explicit parent storage instead of JS object reference |
| `InterleavedBufferAttribute.itemSize` | `attributes.rs` / `InterleavedBufferAttribute::item_size` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.offset` | `attributes.rs` / `InterleavedBufferAttribute::offset` | 已实现 | 具体源码已核；本地运行待验 |
| `InterleavedBufferAttribute.normalized` | `attributes.rs` / `InterleavedBufferAttribute::normalized` | 已实现 | 具体源码已核；本地运行待验 |

### [Layers](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Layers.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Layers.constructor` | `core.rs` / `Layers::new` | 已实现 | 源码核对；本地运行待验 |
| `Layers.set` | `core.rs` / `Layers::set` | 已实现 | 源码核对；本地运行待验 |
| `Layers.enable` | `core.rs` / `Layers::enable` | 已实现 | 源码核对；本地运行待验 |
| `Layers.enableAll` | `core.rs` / `Layers::enable_all` | 已实现 | 源码核对；本地运行待验 |
| `Layers.toggle` | `core.rs` / `Layers::toggle` | 已实现 | 源码核对；本地运行待验 |
| `Layers.disable` | `core.rs` / `Layers::disable` | 已实现 | 源码核对；本地运行待验 |
| `Layers.disableAll` | `core.rs` / `Layers::disable_all` | 已实现 | 源码核对；本地运行待验 |
| `Layers.test` | `core.rs` / `Layers::test` | 已实现 | 源码核对；本地运行待验 |
| `Layers.isEnabled` | `core.rs` / `Layers::is_enabled` | 已实现 | 源码核对；本地运行待验 |
| `Layers.mask` | `core.rs` / `Layers::mask` | 已实现 | 源码核对；本地运行待验 |

### [Object3D](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Object3D.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Object3D.constructor` | `scene.rs` / `Object3D::new` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.onBeforeShadow` | `—` / `—` | 后续门控 | 渲染阶段回调、GPU资源；不在静态对象实现 |
| `Object3D.onAfterShadow` | `—` / `—` | 后续门控 | 渲染阶段回调、GPU资源；不在静态对象实现 |
| `Object3D.onBeforeRender` | `—` / `—` | 后续门控 | 渲染阶段回调、GPU资源；不在静态对象实现 |
| `Object3D.onAfterRender` | `—` / `—` | 后续门控 | 渲染阶段回调、GPU资源；不在静态对象实现 |
| `Object3D.applyMatrix4` | `scene.rs` / `Object3D::apply_matrix4` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.applyQuaternion` | `scene.rs` / `Object3D::apply_quaternion` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.setRotationFromAxisAngle` | `scene.rs` / `Object3D::set_rotation_from_axis_angle` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.setRotationFromEuler` | `scene.rs` / `Object3D::set_rotation_from_euler` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.setRotationFromMatrix` | `scene.rs` / `Object3D::set_rotation_from_matrix` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.setRotationFromQuaternion` | `scene.rs` / `Object3D::set_rotation_from_quaternion` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.rotateOnAxis` | `scene.rs` / `Object3D::rotate_on_axis` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.rotateOnWorldAxis` | `core.rs` / `Scene::rotate_on_world_axis_at` | 部分 | 正确处理 native affine parent；非对象直接属性 |
| `Object3D.rotateX` | `scene.rs` / `Object3D::rotate_x` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.rotateY` | `scene.rs` / `Object3D::rotate_y` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.rotateZ` | `scene.rs` / `Object3D::rotate_z` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.translateOnAxis` | `scene.rs` / `Object3D::translate_on_axis` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.translateX` | `scene.rs` / `Object3D::translate_x` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.translateY` | `scene.rs` / `Object3D::translate_y` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.translateZ` | `scene.rs` / `Object3D::translate_z` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.localToWorld` | `arena.rs` / `SceneArena::local_to_world` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.worldToLocal` | `arena.rs` / `SceneArena::world_to_local` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.lookAt` | `scene.rs` / `Object3D::look_at` | 本地专项 | 本地独立修订 |
| `Object3D.add` | `arena.rs` / `SceneArena::insert` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.remove` | `arena.rs` / `SceneArena::remove_from_parent` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.removeFromParent` | `arena.rs` / `SceneArena::remove_from_parent` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.clear` | `arena.rs` / `SceneArena::detach_children` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.attach` | `arena.rs` / `SceneArena::reparent` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.getObjectById` | `arena.rs` / `SceneArena::get` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.getObjectByName` | `arena.rs` / `SceneArena::find_name` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.getObjectByProperty` | `arena.rs` / `SceneArena::find_in_subtree` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.getObjectsByProperty` | `arena.rs` / `SceneArena::find_all_in_subtree` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.getWorldPosition` | `arena.rs` / `SceneArena::world_position` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.getWorldQuaternion` | `arena.rs` / `SceneArena::world_quaternion` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.getWorldScale` | `arena.rs` / `SceneArena::world_scale` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.getWorldDirection` | `arena.rs` / `SceneArena::world_direction` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.raycast` | `core.rs` / `Raycaster::intersect_object` | 部分 | 由 Raycaster 进入 typed dispatch |
| `Object3D.intersectsFrustum` | `core.rs` / `Scene::intersects_frustum_at` | 部分 | 通过 scene bounds |
| `Object3D.traverse` | `arena.rs` / `SceneArena::visit_subtree` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.traverseVisible` | `arena.rs` / `SceneArena::visit_visible_subtree` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.traverseAncestors` | `arena.rs` / `SceneArena::visit_ancestors` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.updateMatrix` | `scene.rs` / `Object3D::update_matrix` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.updateMatrixWorld` | `arena.rs` / `SceneArena::snapshot_world_transforms` | 部分 | 按需快照；无原版 changed flag cache |
| `Object3D.updateWorldMatrix` | `arena.rs` / `SceneArena::snapshot_world_transforms` | 部分 | 按需快照；无原版 changed flag cache |
| `Object3D.toJSON` | `three_json.rs` / `static Scene writer` | 部分 | 静态 scene JSON 子集 |
| `Object3D.clone` | `arena.rs` / `SceneArena::clone_subtree` | 部分 | Rust owned scene / stable IDs; typed predicates or explicit parent ownership |
| `Object3D.copy` | `arena.rs` / `SceneArena::copy_payload_from` | 部分 | same-native-type nonrecursive copy into stable target; parent/children retained, no recursive append or JS resource-pointer semantics |
| `Object3D.dispose` | `arena.rs` / `SceneArena::remove_subtree` | 部分 | Rust 所有权销毁，不是 GPU dispose 事件 |
| `Object3D.isObject3D` | `scene.rs` / `Object3D` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Object3D.uuid` | `three_json.rs` / `scene writer generated record ID` | 部分 | native stable identity is NodeId/NodePath; no authored Object3D UUID |
| `Object3D.name` | `scene.rs` / `Object3D::name` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.type` | `scene.rs` / `Object3D` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Object3D.parent` | `arena.rs` / `SceneArena::parent` | 部分 | 场景 arena 管理；值树也可用 |
| `Object3D.children` | `arena.rs` / `SceneArena::children` | 部分 | 场景 arena 管理；值树也可用 |
| `Object3D.up` | `scene.rs` / `Object3D::up` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.matrix` | `scene.rs` / `Object3D::matrix` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.matrixWorld` | `arena.rs` / `SceneArena::world_matrix` | 部分 | 按需解析，不是可变缓存字段 |
| `Object3D.matrixAutoUpdate` | `scene.rs` / `Object3D::matrix_auto_update` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.matrixWorldAutoUpdate` | `arena.rs` / `SceneArena::snapshot_world_transforms_with_overrides` | 部分 | caller-owned explicit world transform snapshot; descendants inherit it; no persistent auto-update flag |
| `Object3D.matrixWorldNeedsUpdate` | `—` / `—` | 缺失 | Object3D 未提供这些原版独立字段 |
| `Object3D.layers` | `scene.rs` / `Object3D::layers` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.visible` | `scene.rs` / `Object3D::visible` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.castShadow` | `scene.rs` / `Object3D::cast_shadow` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.receiveShadow` | `scene.rs` / `Object3D::receive_shadow` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.frustumCulled` | `arena_culling.rs` / `FrustumCullBounds`, `ArenaWorldSnapshot::plan_frustum / plan_frustum_array` | 部分 | explicit per-entry conservative caller bounds/disabled admission; no stored Object3D flag or renderer coupling |
| `Object3D.renderOrder` | `scene.rs` / `Object3D::render_order` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.animations` | `—` / `—` | 后续门控 | 动画阶段 |
| `Object3D.customDepthMaterial` | `—` / `—` | 后续门控 | 渲染阶段回调、GPU资源；不在静态对象实现 |
| `Object3D.customDistanceMaterial` | `—` / `—` | 后续门控 | 渲染阶段回调、GPU资源；不在静态对象实现 |
| `Object3D.static` | `—` / `—` | 缺失 | Object3D 未提供这些原版独立字段 |
| `Object3D.userData` | `scene.rs` / `Object3D::user_data` | 部分 | BTreeMap<String,String> 非任意 JSON |
| `Object3D.pivot` | `scene.rs` / `Object3D::pivot` | 已实现 | 源码核对；本地运行待验 |
| `Object3D.id` | `arena.rs` / `NodeId` | 部分 | generational handle，不是 JS 全局整数 |
| `Object3D.position` | `scene.rs` / `Object3D::position` | 部分 | native TRS；Euler 与 quaternion 同步方式不同 |
| `Object3D.rotation` | `scene.rs` / `Object3D::rotation` | 部分 | native TRS；Euler 与 quaternion 同步方式不同 |
| `Object3D.quaternion` | `scene.rs` / `Object3D::quaternion` | 部分 | 由 Euler 计算，而非独立联动属性 |
| `Object3D.scale` | `scene.rs` / `Object3D::scale` | 部分 | native TRS；Euler 与 quaternion 同步方式不同 |

### [Raycaster](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Raycaster.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Raycaster.constructor` | `core.rs` / `Raycaster::new` | 部分 | constructor 对应 new；ray 类型 native |
| `Raycaster.set` | `core.rs` / `Raycaster::set` | 部分 | constructor 对应 new；ray 类型 native |
| `Raycaster.setFromCamera` | `core.rs` / `Raycaster::set_from_camera` | 已实现 | 源码核对；本地运行待验 |
| `Raycaster.setFromXRController` | `—` / `—` | 后续门控 | 设备 XR 输入不在普通建模范围 |
| `Raycaster.intersectObject` | `core.rs` / `Raycaster::intersect_object` | 已实现 | 源码核对；本地运行待验 |
| `Raycaster.intersectObjects` | `core.rs` / `Raycaster::intersect_objects` | 已实现 | 源码核对；本地运行待验 |
| `Raycaster.ray` | `core.rs` / `Raycaster::ray` | 已实现 | 源码核对；本地运行待验 |
| `Raycaster.near` | `core.rs` / `Raycaster::near` | 已实现 | 源码核对；本地运行待验 |
| `Raycaster.far` | `core.rs` / `Raycaster::far` | 已实现 | 源码核对；本地运行待验 |
| `Raycaster.camera` | `core.rs` / `Raycaster::camera_frame` | 部分 | native world/view 快照 |
| `Raycaster.layers` | `core.rs` / `Raycaster::layers` | 已实现 | 源码核对；本地运行待验 |
| `Raycaster.params` | `core.rs` / `Raycaster::line_threshold / point_threshold` | 部分 | typed thresholds；原版完整参数未核 |

### [RenderTarget](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/RenderTarget.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `RenderTarget.constructor` | `targets.rs` / `RenderTarget::new` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.texture` | `targets.rs` / `RenderTarget::texture` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.depthTexture` | `targets.rs` / `RenderTarget::depth_texture` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.setSize` | `targets.rs` / `RenderTarget::set_size` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.clone` | `targets.rs` / `RenderTarget::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `RenderTarget.copy` | `targets.rs` / `RenderTarget::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `RenderTarget.dispose` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.isRenderTarget` | `targets.rs` / `RenderTarget` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `RenderTarget.width` | `targets.rs` / `RenderTarget::width` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.height` | `targets.rs` / `RenderTarget::height` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.depth` | `targets.rs` / `RenderTarget::depth` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.scissor` | `targets.rs` / `RenderTarget::scissor` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.scissorTest` | `targets.rs` / `RenderTarget::scissor_test` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.viewport` | `targets.rs` / `RenderTarget::viewport` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.textures` | `targets.rs` / `RenderTarget::textures` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.depthBuffer` | `targets.rs` / `RenderTarget::options.depth_buffer` | 部分 | actual CPU attachment data/rect; GPU behavior gated |
| `RenderTarget.stencilBuffer` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.resolveColorBuffer` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.resolveDepthBuffer` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.resolveStencilBuffer` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.storeMultisampledColorBuffer` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.storeMultisampledDepthBuffer` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.storeMultisampledStencilBuffer` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.samples` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.multiview` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |
| `RenderTarget.useArrayDepthTexture` | `—` / `—` | 后续门控 | native CPU constructor rejects stencil/multisampling; GPU attachment behavior deferred |

### [RenderTarget3D](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/RenderTarget3D.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `RenderTarget3D.constructor` | `targets.rs` / `RenderTarget3D::new / RenderTarget::depth` | 已实现 | native CPU volume target only |
| `RenderTarget3D.isRenderTarget3D` | `targets.rs` / `RenderTarget3D` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `RenderTarget3D.depth` | `targets.rs` / `RenderTarget3D::new / RenderTarget::depth` | 已实现 | native CPU volume target only |

### [Timer](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Timer.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Timer.constructor` | `runtime.rs` / `Timer::new` | 已实现 | 源码核对；本地运行待验 |
| `Timer.connect` | `runtime.rs` / `Timer::set_visible` | 部分 | native 调用方传可见性，无浏览器 DOM 监听器 |
| `Timer.disconnect` | `runtime.rs` / `Timer::set_visible` | 部分 | native 调用方传可见性，无浏览器 DOM 监听器 |
| `Timer.getDelta` | `runtime.rs` / `Timer::get_delta` | 已实现 | 源码核对；本地运行待验 |
| `Timer.getElapsed` | `runtime.rs` / `Timer::get_elapsed` | 已实现 | 源码核对；本地运行待验 |
| `Timer.getTimescale` | `runtime.rs` / `Timer::get_timescale` | 已实现 | 源码核对；本地运行待验 |
| `Timer.setTimescale` | `runtime.rs` / `Timer::set_timescale` | 已实现 | 源码核对；本地运行待验 |
| `Timer.reset` | `runtime.rs` / `Timer::reset` | 已实现 | 源码核对；本地运行待验 |
| `Timer.dispose` | `runtime.rs` / `Timer Rust ownership` | 部分 | no DOM listener attachment; owned timer release |
| `Timer.update` | `runtime.rs` / `Timer::update` | 已实现 | 源码核对；本地运行待验 |

### [Uniform](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/Uniform.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Uniform.constructor` | `runtime.rs` / `Uniform::new` | 已实现 | 源码核对；本地运行待验 |
| `Uniform.clone` | `runtime.rs` / `Uniform::value / Clone` | 部分 | typed UniformValue；Rust clone |
| `Uniform.value` | `runtime.rs` / `Uniform::value / Clone` | 部分 | typed UniformValue；Rust clone |

### [UniformsGroup](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/core/UniformsGroup.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `UniformsGroup.constructor` | `runtime.rs` / `UniformsGroup::new` | 已实现 | 源码核对；本地运行待验 |
| `UniformsGroup.add` | `runtime.rs` / `UniformsGroup::add` | 已实现 | 源码核对；本地运行待验 |
| `UniformsGroup.remove` | `runtime.rs` / `UniformsGroup::remove` | 部分 | Rust index instead of JS object identity |
| `UniformsGroup.setName` | `runtime.rs` / `UniformsGroup::set_name` | 已实现 | 源码核对；本地运行待验 |
| `UniformsGroup.setUsage` | `runtime.rs` / `UniformsGroup::set_usage` | 已实现 | 源码核对；本地运行待验 |
| `UniformsGroup.dispose` | `—` / `—` | 后续门控 | GPU资源绑定由后端管理 |
| `UniformsGroup.copy` | `runtime.rs` / `UniformsGroup::Clone` | 部分 | native value clone |
| `UniformsGroup.clone` | `runtime.rs` / `UniformsGroup::Clone` | 部分 | native value clone |
| `UniformsGroup.isUniformsGroup` | `runtime.rs` / `UniformsGroup` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `UniformsGroup.name` | `runtime.rs` / `UniformsGroup::name` | 已实现 | 源码核对；本地运行待验 |
| `UniformsGroup.usage` | `runtime.rs` / `UniformsGroup::usage` | 已实现 | 源码核对；本地运行待验 |
| `UniformsGroup.uniforms` | `runtime.rs` / `UniformsGroup::uniforms` | 已实现 | 源码核对；本地运行待验 |

## objects

### [BatchedMesh](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/BatchedMesh.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `BatchedMesh.constructor` | `objects.rs` / `BatchedMesh::new` | 部分 | native constructor |
| `BatchedMesh.maxInstanceCount` | `objects.rs` / `BatchedMesh::max_instances` | 部分 | native capacity |
| `BatchedMesh.instanceCount` | `objects.rs` / `BatchedMesh::instance_count` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.unusedVertexCount` | `objects.rs` / `BatchedMesh::unused_vertex_count` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.unusedIndexCount` | `objects.rs` / `BatchedMesh::unused_index_count` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.validateInstanceId` | `objects.rs` / `BatchedMesh::validate_instance_id` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.validateGeometryId` | `objects.rs` / `BatchedMesh::validate_geometry_id` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.setCustomSort` | `objects.rs` / `BatchedMesh::prepare_draws_by` | 已实现 | native per-plan typed comparator; camera depth and stable ties, no GPU execution |
| `BatchedMesh.computeBoundingBox` | `objects.rs` / `BatchedMesh::compute_bounding_box` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.computeBoundingSphere` | `objects.rs` / `BatchedMesh::compute_bounding_sphere` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.addInstance` | `objects.rs` / `BatchedMesh::add_instance` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.addGeometry` | `objects.rs` / `BatchedMesh::add_geometry` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.setGeometryAt` | `objects.rs` / `BatchedMesh::set_geometry_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.deleteGeometry` | `objects.rs` / `BatchedMesh::delete_geometry_and_instances` | 部分 | explicit cascading native variant |
| `BatchedMesh.deleteInstance` | `objects.rs` / `BatchedMesh::delete_instance` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.optimize` | `objects.rs` / `BatchedMesh::optimize` | 部分 | native trim empty tail; no packed GPU ranges |
| `BatchedMesh.getBoundingBoxAt` | `objects.rs` / `BatchedMesh::get_bounding_box_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.getBoundingSphereAt` | `objects.rs` / `BatchedMesh::get_bounding_sphere_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.setMatrixAt` | `objects.rs` / `BatchedMesh::set_matrix_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.getMatrixAt` | `objects.rs` / `BatchedMesh::get_matrix_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.setColorAt` | `objects.rs` / `BatchedMesh::set_color_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.getColorAt` | `objects.rs` / `BatchedMesh::get_color_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.setVisibleAt` | `objects.rs` / `BatchedMesh::set_visible_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.getVisibleAt` | `objects.rs` / `BatchedMesh::get_visible_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.setGeometryIdAt` | `objects.rs` / `BatchedMesh::set_geometry_id_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.getGeometryIdAt` | `objects.rs` / `BatchedMesh::get_geometry_id_at` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.getGeometryRangeAt` | `—` / `—` | 后续门控 | 实际 packed GPU offsets/renderer |
| `BatchedMesh.setInstanceCount` | `objects.rs` / `BatchedMesh::set_instance_count` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.setGeometrySize` | `objects.rs` / `BatchedMesh::set_geometry_size` | 已实现 | 源码核对；本地运行待验 |
| `BatchedMesh.raycast` | `core.rs` / `Raycaster::intersect_object` | 部分 | native object dispatch；完整原版字段/边界未核 |
| `BatchedMesh.copy` | `objects.rs` / `BatchedMesh::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `BatchedMesh.dispose` | `—` / `—` | 后续门控 | native Drop owns CPU data; GPU batch resource lifetime deferred |
| `BatchedMesh.onBeforeRender` | `—` / `—` | 后续门控 | 实际 packed GPU offsets/renderer |
| `BatchedMesh.onBeforeShadow` | `—` / `—` | 后续门控 | 实际 packed GPU offsets/renderer |
| `BatchedMesh.isBatchedMesh` | `objects.rs` / `BatchedMesh` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `BatchedMesh.perObjectFrustumCulled` | `objects.rs` / `BatchedMesh::prepare_draws(frusta)` | 部分 | caller supplies frusta, empty means no culling |
| `BatchedMesh.sortObjects` | `objects.rs` / `BatchDrawOrder::Source / Material / FrontToBack / BackToFront` | 部分 | explicit per-plan ordering |
| `BatchedMesh.boundingBox` | `objects.rs` / `BatchedMesh::compute_bounding_box / compute_bounding_sphere` | 部分 | on-demand native bounds |
| `BatchedMesh.boundingSphere` | `objects.rs` / `BatchedMesh::compute_bounding_box / compute_bounding_sphere` | 部分 | on-demand native bounds |
| `BatchedMesh.customSort` | `objects.rs` / `BatchedMesh::prepare_draws_by` | 部分 | caller supplies comparator per plan rather than stored JS closure |
| `BatchedMesh.geometry` | `objects.rs` / `BatchedMesh::geometries` | 部分 | separate owned slots not packed GPU buffer |

### [Bone](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Bone.js)
后续门控：骨骼/动画模块暂不展开。

### [ClippingGroup](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/ClippingGroup.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `ClippingGroup.constructor` | `objects.rs` / `ClippingGroup::new` | 已实现 | 源码核对；本地运行待验 |
| `ClippingGroup.isClippingGroup` | `objects.rs` / `ClippingGroup` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `ClippingGroup.clippingPlanes` | `objects.rs` / `ClippingGroup::clipping_planes` | 部分 | 类型化数据/contains_point；native render 支持另核 |
| `ClippingGroup.enabled` | `objects.rs` / `ClippingGroup::enabled` | 部分 | 类型化数据/contains_point；native render 支持另核 |
| `ClippingGroup.clipIntersection` | `objects.rs` / `ClippingGroup::clip_intersection` | 部分 | 类型化数据/contains_point；native render 支持另核 |
| `ClippingGroup.clipShadows` | `objects.rs` / `ClippingGroup::clip_shadows` | 部分 | 类型化数据/contains_point；native render 支持另核 |

### [Group](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Group.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Group.constructor` | `scene.rs` / `Group::new` | 已实现 | 源码核对；本地运行待验 |
| `Group.isGroup` | `scene.rs` / `Group` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Group.type` | `scene.rs` / `Group` | 部分 | native typed struct/enum identity; no JS type flag/string field |

### [InstancedMesh](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/InstancedMesh.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `InstancedMesh.constructor` | `scene.rs` / `InstancedMesh::new` | 已实现 | 源码核对；本地运行待验 |
| `InstancedMesh.computeBoundingBox` | `scene.rs` / `InstancedMesh::compute_bounding_box` | 已实现 | 源码核对；本地运行待验 |
| `InstancedMesh.computeBoundingSphere` | `scene.rs` / `InstancedMesh::compute_bounding_sphere` | 已实现 | 源码核对；本地运行待验 |
| `InstancedMesh.copy` | `scene.rs` / `InstancedMesh::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `InstancedMesh.getColorAt` | `scene.rs` / `InstancedMesh::get_color_at` | 已实现 | 源码核对；本地运行待验 |
| `InstancedMesh.getMatrixAt` | `scene.rs` / `InstancedMesh::get_matrix_at` | 已实现 | 源码核对；本地运行待验 |
| `InstancedMesh.getMorphAt` | `objects.rs` / `TypedInstancedMesh::get_morph_at` | 部分 | typed native mesh only；骨骼阶段未启动 |
| `InstancedMesh.raycast` | `core.rs` / `Raycaster::intersect_object` | 部分 | native object dispatch；完整原版字段/边界未核 |
| `InstancedMesh.setColorAt` | `scene.rs` / `InstancedMesh::set_color_at` | 已实现 | 源码核对；本地运行待验 |
| `InstancedMesh.setMatrixAt` | `scene.rs` / `InstancedMesh::set_matrix_at` | 已实现 | 源码核对；本地运行待验 |
| `InstancedMesh.setMorphAt` | `objects.rs` / `TypedInstancedMesh::set_morph_at` | 部分 | typed native mesh only；骨骼阶段未启动 |
| `InstancedMesh.updateMorphTargets` | `objects.rs` / `TypedInstancedMesh::update_morph_targets` | 部分 | typed native mesh only；骨骼阶段未启动 |
| `InstancedMesh.dispose` | `—` / `—` | 后续门控 | native Drop owns CPU data; GPU buffers deferred |
| `InstancedMesh.isInstancedMesh` | `scene.rs` / `InstancedMesh` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `InstancedMesh.instanceMatrix` | `scene.rs` / `InstancedMesh per-instance methods` | 部分 | native transforms/colors |
| `InstancedMesh.instanceColor` | `scene.rs` / `InstancedMesh per-instance methods` | 部分 | native transforms/colors |
| `InstancedMesh.morphTexture` | `—` / `—` | 后续门控 | GPU texture storage |
| `InstancedMesh.previousMorphTexture` | `—` / `—` | 后续门控 | GPU texture storage |
| `InstancedMesh.count` | `scene.rs` / `InstancedMesh::count` | 已实现 | 源码核对；本地运行待验 |
| `InstancedMesh.boundingBox` | `scene.rs` / `InstancedMesh::compute_bounding_box / compute_bounding_sphere` | 部分 | on-demand instance bounds |
| `InstancedMesh.boundingSphere` | `scene.rs` / `InstancedMesh::compute_bounding_box / compute_bounding_sphere` | 部分 | on-demand instance bounds |

### [LOD](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/LOD.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `LOD.constructor` | `objects.rs` / `Lod::new` | 部分 | native constructor |
| `LOD.copy` | `objects.rs` / `LOD::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `LOD.addLevel` | `objects.rs` / `Lod::add_level` | 部分 | native level selection；renderer crossfade deferred，hysteresis not claimed exact |
| `LOD.removeLevel` | `objects.rs` / `Lod::remove_level` | 部分 | native level selection；renderer crossfade deferred，hysteresis not claimed exact |
| `LOD.getCurrentLevel` | `objects.rs` / `Lod::get_current_level` | 部分 | native level selection；renderer crossfade deferred，hysteresis not claimed exact |
| `LOD.getTransitionProgress` | `objects.rs` / `Lod::get_transition_progress` | 部分 | native level selection；renderer crossfade deferred，hysteresis not claimed exact |
| `LOD.getObjectForDistance` | `objects.rs` / `Lod::get_object_for_distance` | 部分 | native level selection；renderer crossfade deferred，hysteresis not claimed exact |
| `LOD.raycast` | `core.rs` / `Raycaster::intersect_object` | 部分 | native object dispatch；完整原版字段/边界未核 |
| `LOD.update` | `objects.rs` / `Lod::update` | 部分 | native level selection；renderer crossfade deferred，hysteresis not claimed exact |
| `LOD.toJSON` | `three_json.rs` / `Lod::to_three_json` | 部分 | static Scene record |
| `LOD.isLOD` | `objects.rs` / `Lod` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LOD.type` | `objects.rs` / `Lod` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LOD.autoUpdate` | `objects.rs` / `Lod::auto_update` | 已实现 | 源码核对；本地运行待验 |
| `LOD.transition` | `objects.rs` / `Lod::transition` | 已实现 | 源码核对；本地运行待验 |

### [Line](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Line.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Line.constructor` | `objects.rs` / `Line::new` | 部分 | native constructor |
| `Line.copy` | `objects.rs` / `Line::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `Line.computeLineDistances` | `objects.rs` / `LineObject::compute_line_distances` | 部分 | continuous/segment flag |
| `Line.intersectsFrustum` | `core.rs` / `Scene::intersects_frustum_at` | 部分 | native bounds query through path; sprite-specific exact behavior unverified |
| `Line.raycast` | `core.rs` / `Raycaster::intersect_object` | 部分 | native object dispatch；完整原版字段/边界未核 |
| `Line.updateMorphTargets` | `morph_objects.rs` / `TypedLine::update_morph_targets` | 部分 | typed static morph state only |
| `Line.isLine` | `objects.rs` / `Line` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Line.type` | `objects.rs` / `Line` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Line.geometry` | `objects.rs` / `Line::geometry` | 部分 | native 存储；不同 typed geometry |
| `Line.material` | `objects.rs` / `Line::material` | 部分 | native 存储；不同 typed geometry |
| `Line.morphTargetDictionary` | `morph_objects.rs` / `StaticMorphState::names / weights` | 部分 | typed static wrapper; legacy node does not hold morph arrays |
| `Line.morphTargetInfluences` | `morph_objects.rs` / `StaticMorphState::names / weights` | 部分 | typed static wrapper; legacy node does not hold morph arrays |

### [LineLoop](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/LineLoop.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `LineLoop.constructor` | `objects.rs` / `LineLoop::new` | 部分 | native constructor |
| `LineLoop.isLineLoop` | `objects.rs` / `LineLoop` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LineLoop.type` | `objects.rs` / `LineLoop` | 部分 | native typed struct/enum identity; no JS type flag/string field |

### [LineSegments](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/LineSegments.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `LineSegments.constructor` | `objects.rs` / `LineSegments::new` | 部分 | native constructor |
| `LineSegments.computeLineDistances` | `objects.rs` / `LineObject::compute_line_distances` | 部分 | discontinuous segment mode |
| `LineSegments.isLineSegments` | `objects.rs` / `LineSegments` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LineSegments.type` | `objects.rs` / `LineSegments` | 部分 | native typed struct/enum identity; no JS type flag/string field |

### [Mesh](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Mesh.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Mesh.constructor` | `scene.rs` / `Mesh::new` | 已实现 | 源码核对；本地运行待验 |
| `Mesh.copy` | `scene.rs` / `Mesh::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `Mesh.updateMorphTargets` | `objects.rs` / `TypedMesh::update_morph_targets` | 部分 | typed static mesh wrapper |
| `Mesh.getVertexPosition` | `scene.rs` / `Mesh::get_vertex_position` | 部分 | legacy Mesh plus typed morph 路径 |
| `Mesh.getVertexAttribute` | `scene.rs` / `Mesh::get_vertex_attribute` | 部分 | legacy Mesh plus typed morph 路径 |
| `Mesh.intersectsFrustum` | `core.rs` / `Scene::intersects_frustum_at` | 部分 | native bounds query through path; sprite-specific exact behavior unverified |
| `Mesh.raycast` | `core.rs` / `Raycaster::intersect_object` | 部分 | native object dispatch；完整原版字段/边界未核 |
| `Mesh.isMesh` | `scene.rs` / `Mesh` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Mesh.type` | `scene.rs` / `Mesh` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Mesh.geometry` | `scene.rs` / `Mesh::geometry` | 部分 | native 存储；不同 typed geometry |
| `Mesh.material` | `scene.rs` / `Mesh::material` | 部分 | native 存储；不同 typed geometry |
| `Mesh.morphTargetDictionary` | `objects.rs` / `TypedMesh::morph_target_index / morph_weights` | 部分 | typed static wrapper; no animation |
| `Mesh.morphTargetInfluences` | `objects.rs` / `TypedMesh::morph_target_index / morph_weights` | 部分 | typed static wrapper; no animation |
| `Mesh.count` | `—` / `—` | 后续门控 | native GPU instanced draw count; separate InstancedMesh data |

### [Points](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Points.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Points.constructor` | `objects.rs` / `Points::new` | 部分 | native constructor |
| `Points.copy` | `objects.rs` / `Points::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `Points.intersectsFrustum` | `core.rs` / `Scene::intersects_frustum_at` | 部分 | native bounds query through path; sprite-specific exact behavior unverified |
| `Points.raycast` | `core.rs` / `Raycaster::intersect_object` | 部分 | native object dispatch；完整原版字段/边界未核 |
| `Points.updateMorphTargets` | `morph_objects.rs` / `TypedPoints::update_morph_targets` | 部分 | typed static morph state only |
| `Points.isPoints` | `objects.rs` / `Points` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Points.type` | `objects.rs` / `Points` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Points.geometry` | `objects.rs` / `Points::geometry` | 部分 | native 存储；不同 typed geometry |
| `Points.material` | `objects.rs` / `Points::material` | 部分 | native 存储；不同 typed geometry |
| `Points.morphTargetDictionary` | `morph_objects.rs` / `StaticMorphState::names / weights` | 部分 | typed static wrapper; legacy node does not hold morph arrays |
| `Points.morphTargetInfluences` | `morph_objects.rs` / `StaticMorphState::names / weights` | 部分 | typed static wrapper; legacy node does not hold morph arrays |

### [Skeleton](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Skeleton.js)
后续门控：骨骼/动画模块暂不展开。

### [SkinnedMesh](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/SkinnedMesh.js)
后续门控：骨骼/动画模块暂不展开。

### [Sprite](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/objects/Sprite.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Sprite.constructor` | `objects.rs` / `Sprite::new` | 部分 | native constructor |
| `Sprite.intersectsFrustum` | `core.rs` / `Scene::intersects_frustum_at` | 部分 | native bounds query through path; sprite-specific exact behavior unverified |
| `Sprite.raycast` | `core.rs` / `Raycaster::intersect_object` | 部分 | native object dispatch；完整原版字段/边界未核 |
| `Sprite.copy` | `objects.rs` / `Sprite::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `Sprite.toJSON` | `three_json.rs` / `static Scene sprite record` | 部分 | native model supported subset |
| `Sprite.isSprite` | `objects.rs` / `Sprite` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Sprite.type` | `objects.rs` / `Sprite` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Sprite.geometry` | `objects.rs` / `Sprite::billboard_geometry` | 部分 | camera-facing geometry generated on demand, not shared baked JS quad |
| `Sprite.material` | `objects.rs` / `Sprite::material` | 部分 | native 存储；不同 typed geometry |
| `Sprite.center` | `objects.rs` / `Sprite::center` | 部分 | native 存储；不同 typed geometry |
| `Sprite.count` | `—` / `—` | 后续门控 | GPU multiview/instancing count |

## cameras

### [ArrayCamera](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/ArrayCamera.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `ArrayCamera.constructor` | `cameras.rs` / `ArrayCamera::new` | 已实现 | 源码核对；本地运行待验 |
| `ArrayCamera.isArrayCamera` | `cameras.rs` / `ArrayCamera` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `ArrayCamera.isMultiViewCamera` | `—` / `—` | 后续门控 | GPU multiview |
| `ArrayCamera.cameras` | `cameras.rs` / `ArrayCamera::cameras` | 已实现 | 源码核对；本地运行待验 |
| `ArrayCamera.perCameraFrustumCulled` | `cameras.rs` / `ArrayCamera::per_camera_frustum_culled` | 已实现 | 源码核对；本地运行待验 |
| `ArrayCamera.viewport` | `cameras.rs` / `ArrayCamera::set_viewports / viewport_ndc / ray_from_viewport / visible_views` | 部分 | portable plan; no rendering or GPU multiview |

### [Camera](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/Camera.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Camera.constructor` | `cameras.rs` / `Camera::new` | 已实现 | 源码核对；本地运行待验 |
| `Camera.reversedDepth` | `cameras.rs` / `Camera::clip_space / reversed_depth` | 部分 | native clip range；原版 reversedDepth 座标适配非逐值 |
| `Camera.copy` | `cameras.rs` / `Camera::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `Camera.getWorldDirection` | `cameras.rs` / `Camera::get_world_direction` | 已实现 | 源码核对；本地运行待验 |
| `Camera.updateMatrixWorld` | `arena.rs` / `SceneArena::snapshot_world_transforms` | 部分 | native world transforms，不是原版 camera cache |
| `Camera.updateWorldMatrix` | `arena.rs` / `SceneArena::snapshot_world_transforms` | 部分 | native world transforms，不是原版 camera cache |
| `Camera.clone` | `cameras.rs` / `Camera::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `Camera.isCamera` | `cameras.rs` / `Camera` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Camera.type` | `cameras.rs` / `Camera` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Camera.matrixWorldInverse` | `cameras.rs` / `Camera::view_matrix` | 部分 | 按需逆矩阵，非原版缓存 |
| `Camera.projectionMatrix` | `cameras.rs` / `Camera::projection_matrix` | 已实现 | 源码核对；本地运行待验 |
| `Camera.projectionMatrixInverse` | `cameras.rs` / `Camera::projection_matrix_inverse` | 已实现 | 源码核对；本地运行待验 |
| `Camera.coordinateSystem` | `cameras.rs` / `Camera::clip_space / reversed_depth` | 部分 | native clip range；原版 reversedDepth 座标适配非逐值 |

### [CubeCamera](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/CubeCamera.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `CubeCamera.constructor` | `cameras.rs` / `CubeCamera::new` | 已实现 | 源码核对；本地运行待验 |
| `CubeCamera.updateCoordinateSystem` | `—` / `—` | 后续门控 | native backend staged |
| `CubeCamera.update` | `cameras.rs` / `CubeCamera::update` | 部分 | six camera transforms, no target capture |
| `CubeCamera.type` | `cameras.rs` / `CubeCamera` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `CubeCamera.renderTarget` | `—` / `—` | 后续门控 | native backend staged |
| `CubeCamera.coordinateSystem` | `cameras.rs` / `CubeCamera::cameras / Camera::clip_space` | 部分 | native per-face type; no distinct coordinateSystem field |
| `CubeCamera.activeMipmapLevel` | `—` / `—` | 后续门控 | native backend staged |

### [OrthographicCamera](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/OrthographicCamera.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `OrthographicCamera.constructor` | `cameras.rs` / `OrthographicCamera::new` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.copy` | `cameras.rs` / `OrthographicCamera::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `OrthographicCamera.setViewOffset` | `cameras.rs` / `OrthographicCamera::set_view_offset` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.clearViewOffset` | `cameras.rs` / `OrthographicCamera::clear_view_offset` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.updateProjectionMatrix` | `cameras.rs` / `OrthographicCamera::update_projection_matrix` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.toJSON` | `three_json.rs` / `static Scene camera record` | 部分 | ordinary projection parameters; custom off-axis matrix record limitations |
| `OrthographicCamera.isOrthographicCamera` | `cameras.rs` / `OrthographicCamera` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `OrthographicCamera.type` | `cameras.rs` / `OrthographicCamera` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `OrthographicCamera.zoom` | `cameras.rs` / `OrthographicCamera::zoom` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.view` | `cameras.rs` / `OrthographicCamera::view` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.left` | `cameras.rs` / `OrthographicCamera::left` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.right` | `cameras.rs` / `OrthographicCamera::right` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.top` | `cameras.rs` / `OrthographicCamera::top` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.bottom` | `cameras.rs` / `OrthographicCamera::bottom` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.near` | `cameras.rs` / `OrthographicCamera::near` | 已实现 | 源码核对；本地运行待验 |
| `OrthographicCamera.far` | `cameras.rs` / `OrthographicCamera::far` | 已实现 | 源码核对；本地运行待验 |

### [PerspectiveCamera](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/PerspectiveCamera.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `PerspectiveCamera.constructor` | `cameras.rs` / `PerspectiveCamera::new` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.copy` | `cameras.rs` / `PerspectiveCamera::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `PerspectiveCamera.setFocalLength` | `cameras.rs` / `PerspectiveCamera::set_focal_length` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.getFocalLength` | `cameras.rs` / `PerspectiveCamera::focal_length` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.getEffectiveFOV` | `cameras.rs` / `PerspectiveCamera::effective_fov` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.getFilmWidth` | `cameras.rs` / `PerspectiveCamera::film_width` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.getFilmHeight` | `cameras.rs` / `PerspectiveCamera::film_height` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.getViewBounds` | `cameras.rs` / `PerspectiveCamera::view_bounds` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.getViewSize` | `cameras.rs` / `PerspectiveCamera::view_size` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.setViewOffset` | `cameras.rs` / `PerspectiveCamera::set_view_offset` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.clearViewOffset` | `cameras.rs` / `PerspectiveCamera::clear_view_offset` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.updateProjectionMatrix` | `cameras.rs` / `PerspectiveCamera::update_projection_matrix` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.toJSON` | `three_json.rs` / `static Scene camera record` | 部分 | ordinary projection parameters; custom off-axis matrix record limitations |
| `PerspectiveCamera.isPerspectiveCamera` | `cameras.rs` / `PerspectiveCamera` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `PerspectiveCamera.type` | `cameras.rs` / `PerspectiveCamera` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `PerspectiveCamera.fov` | `cameras.rs` / `PerspectiveCamera::fov` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.zoom` | `cameras.rs` / `PerspectiveCamera::zoom` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.near` | `cameras.rs` / `PerspectiveCamera::near` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.far` | `cameras.rs` / `PerspectiveCamera::far` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.focus` | `cameras.rs` / `PerspectiveCamera::focus` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.aspect` | `cameras.rs` / `PerspectiveCamera::aspect` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.view` | `cameras.rs` / `PerspectiveCamera::view` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.filmGauge` | `cameras.rs` / `PerspectiveCamera::film_gauge` | 已实现 | 源码核对；本地运行待验 |
| `PerspectiveCamera.filmOffset` | `cameras.rs` / `PerspectiveCamera::film_offset` | 已实现 | 源码核对；本地运行待验 |

### [StereoCamera](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/cameras/StereoCamera.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `StereoCamera.constructor` | `cameras.rs` / `StereoCamera::new` | 已实现 | 源码核对；本地运行待验 |
| `StereoCamera.update` | `cameras.rs` / `StereoCamera::update` | 部分 | native stereo projections; layer/world exact parity remains unverified |
| `StereoCamera.type` | `cameras.rs` / `StereoCamera` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `StereoCamera.aspect` | `cameras.rs` / `StereoCamera::aspect` | 已实现 | 源码核对；本地运行待验 |
| `StereoCamera.eyeSep` | `cameras.rs` / `StereoCamera::eye_sep` | 已实现 | 源码核对；本地运行待验 |
| `StereoCamera.cameraL` | `cameras.rs` / `StereoCamera::camera_l` | 已实现 | 源码核对；本地运行待验 |
| `StereoCamera.cameraR` | `cameras.rs` / `StereoCamera::camera_r` | 已实现 | 源码核对；本地运行待验 |

## lights

### [AmbientLight](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/AmbientLight.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `AmbientLight.constructor` | `lights.rs` / `AmbientLight::new (crate-private), concrete Light wrappers` | 部分 | native parameters |
| `AmbientLight.isAmbientLight` | `lights.rs` / `AmbientLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `AmbientLight.type` | `lights.rs` / `AmbientLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |

### [DirectionalLight](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/DirectionalLight.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `DirectionalLight.constructor` | `lights.rs` / `DirectionalLight::new (crate-private), concrete Light wrappers` | 部分 | native parameters |
| `DirectionalLight.dispose` | `—` / `—` | 后续门控 | GPU shadow resource lifetime; native values drop |
| `DirectionalLight.copy` | `lights.rs` / `DirectionalLight::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `DirectionalLight.toJSON` | `three_json.rs` / `static Scene Light record` | 部分 | ordinary light subset; projected/IES/probe resources unsupported |
| `DirectionalLight.isDirectionalLight` | `lights.rs` / `DirectionalLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `DirectionalLight.type` | `lights.rs` / `DirectionalLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `DirectionalLight.target` | `lights.rs` / `Light::target` | 部分 | point in parent frame, not separate Object3D |
| `DirectionalLight.shadow` | `lights.rs` / `Light::shadow_parameters / shadow_camera` | 部分 | configuration; no shadow map texture |

### [DirectionalLightShadow](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/DirectionalLightShadow.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `DirectionalLightShadow.constructor` | `lights.rs` / `DirectionalLightShadow::new` | 部分 | native camera/explicit parameters |
| `DirectionalLightShadow.isDirectionalLightShadow` | `lights.rs` / `DirectionalLightShadow` | 部分 | native typed struct/enum identity; no JS type flag/string field |

### [HemisphereLight](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/HemisphereLight.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `HemisphereLight.constructor` | `lights.rs` / `HemisphereLight::new (crate-private), concrete Light wrappers` | 部分 | native parameters |
| `HemisphereLight.copy` | `lights.rs` / `HemisphereLight::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `HemisphereLight.toJSON` | `three_json.rs` / `static Scene Light record` | 部分 | ordinary light subset; projected/IES/probe resources unsupported |
| `HemisphereLight.isHemisphereLight` | `lights.rs` / `HemisphereLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `HemisphereLight.type` | `lights.rs` / `HemisphereLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `HemisphereLight.groundColor` | `lights.rs` / `Light::ground_color` | 已实现 | 源码核对；本地运行待验 |

### [Light](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/Light.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Light.registerNode` | `—` / `—` | 后续门控 | renderer TSL node registry deferred |
| `Light.constructor` | `lights.rs` / `Light::new (crate-private), concrete Light wrappers` | 部分 | native parameters |
| `Light.copy` | `lights.rs` / `Light::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `Light.toJSON` | `three_json.rs` / `static Scene Light record` | 部分 | ordinary light subset; projected/IES/probe resources unsupported |
| `Light.isLight` | `lights.rs` / `Light` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Light.type` | `lights.rs` / `Light` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Light.color` | `lights.rs` / `Light::color` | 已实现 | 源码核对；本地运行待验 |
| `Light.intensity` | `lights.rs` / `Light::intensity` | 已实现 | 源码核对；本地运行待验 |

### [LightProbe](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/LightProbe.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `LightProbe.constructor` | `lights.rs` / `LightProbe::new` | 部分 | light wrappers/native parameters |
| `LightProbe.copy` | `lights.rs` / `LightProbe::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `LightProbe.toJSON` | `three_json.rs / loaders.rs` / `LightProbe::to_three_json / ObjectLoader::parse` | 已实现 | static flat 27-float SH order; r188 deprecates probe renderer evaluation, no runtime parity claim |
| `LightProbe.isLightProbe` | `lights.rs` / `LightProbe` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LightProbe.type` | `lights.rs` / `LightProbe` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LightProbe.sh` | `lights.rs` / `LightProbe::sh` | 已实现 | 源码核对；本地运行待验 |

### [LightShadow](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/LightShadow.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `LightShadow.constructor` | `lights.rs` / `LightShadow::new` | 部分 | native camera/explicit parameters |
| `LightShadow.getViewportCount` | `lights.rs` / `LightShadow::shadow_matrix_in_atlas` | 部分 | caller provides explicit atlas rect; no cached renderer atlas state |
| `LightShadow.getCamera` | `lights.rs` / `LightShadow::camera` | 已实现 | ordinary native camera field |
| `LightShadow.getFrustum` | `lights.rs` / `LightShadow::frustum` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.updateMatrices` | `lights.rs` / `LightShadow::shadow_matrix / shadow_matrix_in_atlas` | 部分 | actual world-to-texture projection；camera pose更新在 light subtype；native clip depth range |
| `LightShadow.getViewport` | `lights.rs` / `LightShadow::shadow_matrix_in_atlas` | 部分 | caller provides explicit atlas rect; no cached renderer atlas state |
| `LightShadow.getFrameExtents` | `lights.rs` / `LightShadow::shadow_matrix_in_atlas` | 部分 | caller provides explicit atlas rect; no cached renderer atlas state |
| `LightShadow.dispose` | `—` / `—` | 后续门控 | WebGPU node/custom render texture ownership |
| `LightShadow.copy` | `lights.rs` / `LightShadow::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `LightShadow.clone` | `lights.rs` / `LightShadow::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `LightShadow.toJSON` | `three_json.rs` / `static Scene shadow description` | 部分 | parameters and optional camera via Light; separate standalone shadow record not present |
| `LightShadow.camera` | `lights.rs` / `LightShadow::camera` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.intensity` | `lights.rs` / `LightShadow::intensity` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.bias` | `lights.rs` / `LightShadow::bias` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.biasNode` | `—` / `—` | 后续门控 | WebGPU node/custom render texture ownership |
| `LightShadow.filterNode` | `—` / `—` | 后续门控 | WebGPU node/custom render texture ownership |
| `LightShadow.shadowNode` | `—` / `—` | 后续门控 | WebGPU node/custom render texture ownership |
| `LightShadow.normalBias` | `lights.rs` / `LightShadow::normal_bias` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.radius` | `lights.rs` / `LightShadow::radius` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.blurSamples` | `lights.rs` / `LightShadow::blur_samples` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.mapSize` | `lights.rs` / `LightShadow::map_size` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.mapType` | `lights.rs` / `LightShadow::map_type` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.map` | `—` / `—` | 后续门控 | WebGPU node/custom render texture ownership |
| `LightShadow.mapPass` | `—` / `—` | 后续门控 | WebGPU node/custom render texture ownership |
| `LightShadow.matrix` | `lights.rs` / `LightShadow::shadow_matrix / shadow_matrix_in_atlas` | 部分 | actual world-to-texture projection；camera pose更新在 light subtype；native clip depth range |
| `LightShadow.autoUpdate` | `lights.rs` / `LightShadow::auto_update` | 已实现 | 源码核对；本地运行待验 |
| `LightShadow.needsUpdate` | `lights.rs` / `LightShadow::needs_update` | 已实现 | 源码核对；本地运行待验 |

### [PointLight](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/PointLight.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `PointLight.constructor` | `lights.rs` / `PointLight::new (crate-private), concrete Light wrappers` | 部分 | native parameters |
| `PointLight.power` | `lights.rs` / `Light::power / set_power` | 已实现 | 源码核对；本地运行待验 |
| `PointLight.dispose` | `—` / `—` | 后续门控 | GPU shadow resource lifetime; native values drop |
| `PointLight.copy` | `lights.rs` / `PointLight::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `PointLight.toJSON` | `three_json.rs` / `static Scene Light record` | 部分 | ordinary light subset; projected/IES/probe resources unsupported |
| `PointLight.isPointLight` | `lights.rs` / `PointLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `PointLight.type` | `lights.rs` / `PointLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `PointLight.distance` | `lights.rs` / `Light::distance` | 已实现 | 源码核对；本地运行待验 |
| `PointLight.decay` | `lights.rs` / `Light::decay` | 已实现 | 源码核对；本地运行待验 |
| `PointLight.shadow` | `lights.rs` / `Light::shadow_parameters / shadow_camera` | 部分 | configuration; no shadow map texture |
| `PointLight.intensity` | `lights.rs` / `Light::intensity` | 已实现 | native light field |

### [PointLightShadow](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/PointLightShadow.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `PointLightShadow.constructor` | `lights.rs` / `PointLightShadow::new` | 部分 | native camera/explicit parameters |
| `PointLightShadow.isPointLightShadow` | `lights.rs` / `PointLightShadow` | 部分 | native typed struct/enum identity; no JS type flag/string field |

### [RectAreaLight](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/RectAreaLight.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `RectAreaLight.constructor` | `lights.rs` / `RectAreaLight::new (crate-private), concrete Light wrappers` | 部分 | native parameters |
| `RectAreaLight.power` | `lights.rs` / `RectAreaLight::power` | 已实现 | 源码核对；本地运行待验 |
| `RectAreaLight.copy` | `lights.rs` / `RectAreaLight::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `RectAreaLight.toJSON` | `three_json.rs` / `static Scene Light record` | 部分 | ordinary light subset; projected/IES/probe resources unsupported |
| `RectAreaLight.isRectAreaLight` | `lights.rs` / `RectAreaLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `RectAreaLight.type` | `lights.rs` / `RectAreaLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `RectAreaLight.width` | `lights.rs` / `RectAreaLight::width` | 已实现 | 源码核对；本地运行待验 |
| `RectAreaLight.height` | `lights.rs` / `RectAreaLight::height` | 已实现 | 源码核对；本地运行待验 |
| `RectAreaLight.intensity` | `lights.rs` / `RectAreaLight::intensity` | 已实现 | 源码核对；本地运行待验 |

### [SpotLight](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/SpotLight.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `SpotLight.constructor` | `lights.rs` / `SpotLight::new (crate-private), concrete Light wrappers` | 部分 | native parameters |
| `SpotLight.power` | `lights.rs` / `Light::power / set_power` | 已实现 | 源码核对；本地运行待验 |
| `SpotLight.dispose` | `—` / `—` | 后续门控 | GPU shadow resource lifetime; native values drop |
| `SpotLight.copy` | `lights.rs` / `SpotLight::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `SpotLight.toJSON` | `three_json.rs` / `static Scene Light record` | 部分 | ordinary light subset; projected/IES/probe resources unsupported |
| `SpotLight.isSpotLight` | `lights.rs` / `SpotLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `SpotLight.type` | `lights.rs` / `SpotLight` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `SpotLight.target` | `lights.rs` / `Light::target` | 部分 | point in parent frame, not separate Object3D |
| `SpotLight.distance` | `lights.rs` / `Light::distance` | 已实现 | 源码核对；本地运行待验 |
| `SpotLight.angle` | `lights.rs` / `Light::angle` | 已实现 | 源码核对；本地运行待验 |
| `SpotLight.penumbra` | `lights.rs` / `Light::penumbra` | 已实现 | 源码核对；本地运行待验 |
| `SpotLight.decay` | `lights.rs` / `Light::decay` | 已实现 | 源码核对；本地运行待验 |
| `SpotLight.map` | `lights.rs` / `Light::spot_map` | 部分 | native texture modulation |
| `SpotLight.shadow` | `lights.rs` / `Light::shadow_parameters / shadow_camera` | 部分 | configuration; no shadow map texture |
| `SpotLight.intensity` | `lights.rs` / `Light::intensity` | 已实现 | native light field |

### [SpotLightShadow](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/lights/SpotLightShadow.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `SpotLightShadow.constructor` | `lights.rs` / `SpotLightShadow::new` | 部分 | native camera/explicit parameters |
| `SpotLightShadow.updateMatrices` | `lights.rs` / `SpotLightShadow::update` | 部分 | projection/pose; no renderer |
| `SpotLightShadow.copy` | `lights.rs` / `SpotLightShadow::Clone` | 部分 | owned native Clone rather than mutating JS copy/source references |
| `SpotLightShadow.toJSON` | `three_json.rs` / `static Scene spot shadow description` | 部分 | focus/aspect serialized via light |
| `SpotLightShadow.isSpotLightShadow` | `lights.rs` / `SpotLightShadow` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `SpotLightShadow.focus` | `lights.rs` / `Light::spot_focus / spot_aspect` | 部分 | native light stores these instead of shadow wrapper |
| `SpotLightShadow.aspect` | `lights.rs` / `Light::spot_focus / spot_aspect` | 部分 | native light stores these instead of shadow wrapper |

## materials

### [LineBasicMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/LineBasicMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `LineBasicMaterial.constructor` | `materials.rs` / `LineBasicMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `LineBasicMaterial.copy` | `materials.rs` / `LineBasicMaterial::Clone` | 部分 | native clone |
| `LineBasicMaterial.isLineBasicMaterial` | `materials.rs` / `LineBasicMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LineBasicMaterial.type` | `materials.rs` / `LineBasicMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LineBasicMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `LineBasicMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `LineBasicMaterial.linewidth` | `materials.rs` / `MaterialModel::LineBasic` | 部分 | typed model |
| `LineBasicMaterial.linecap` | `materials.rs` / `MaterialOptions::wireframe_linecap / wireframe_linejoin` | 部分 | native wireframe cap/join state, ordinary renderer line cap semantics not claimed |
| `LineBasicMaterial.linejoin` | `materials.rs` / `MaterialOptions::wireframe_linecap / wireframe_linejoin` | 部分 | native wireframe cap/join state, ordinary renderer line cap semantics not claimed |
| `LineBasicMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

### [LineDashedMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/LineDashedMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `LineDashedMaterial.constructor` | `materials.rs` / `LineDashedMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `LineDashedMaterial.copy` | `materials.rs` / `LineDashedMaterial::Clone` | 部分 | native clone |
| `LineDashedMaterial.isLineDashedMaterial` | `materials.rs` / `LineDashedMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LineDashedMaterial.type` | `materials.rs` / `LineDashedMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `LineDashedMaterial.scale` | `materials.rs` / `MaterialModel::LineDashed` | 部分 | typed model |
| `LineDashedMaterial.dashSize` | `materials.rs` / `MaterialModel::LineDashed` | 部分 | typed model |
| `LineDashedMaterial.gapSize` | `materials.rs` / `MaterialModel::LineDashed` | 部分 | typed model |

### [Material](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/Material.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Material.constructor` | `materials.rs` / `Material::new` | 已实现 | 源码核对；本地运行待验 |
| `Material.alphaTest` | `materials.rs` / `MaterialOptions::set_alpha_test` | 部分 | checked threshold and version crossing zero, renderer discard not claimed |
| `Material.onBeforeRender` | `—` / `—` | 后续门控 | GPU program/cache/lifecycle |
| `Material.onBeforeCompile` | `—` / `—` | 后续门控 | GPU program/cache/lifecycle |
| `Material.customProgramCacheKey` | `—` / `—` | 后续门控 | GPU program/cache/lifecycle |
| `Material.setValues` | `materials.rs` / `MeshStandardMaterial::set_values` | 部分 | typed patch and validation |
| `Material.toJSON` | `three_json_records.rs / loaders.rs` / `material writer / MaterialLoader::parse` | 部分 | static JSON subset |
| `Material.fromJSON` | `three_json_records.rs / loaders.rs` / `material writer / MaterialLoader::parse` | 部分 | static JSON subset |
| `Material.clone` | `materials.rs` / `Material::Clone` | 部分 | owned values, Arc texture sharing |
| `Material.copy` | `materials.rs` / `Material::Clone` | 部分 | owned values, Arc texture sharing |
| `Material.dispose` | `—` / `—` | 后续门控 | GPU program/cache/lifecycle |
| `Material.needsUpdate` | `materials.rs` / `MaterialOptions::mark_needs_update` | 部分 | explicit native revision, GPU program invalidation deferred |
| `Material.isMaterial` | `materials.rs` / `Material` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Material.uuid` | `three_json.rs` / `MeshStandardMaterial::to_three_json_record(uuid)` | 部分 | external record id; no stored UUID |
| `Material.name` | `scene.rs` / `MeshStandardMaterial::name` | 部分 | native material data |
| `Material.type` | `materials.rs` / `Material` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Material.blending` | `materials.rs` / `MaterialOptions::blending` | 部分 | typed state; backend execution not claimed |
| `Material.side` | `materials.rs` / `MaterialOptions::side` | 部分 | typed state; backend execution not claimed |
| `Material.vertexColors` | `scene.rs` / `MeshStandardMaterial::vertex_colors` | 部分 | native material data |
| `Material.opacity` | `scene.rs` / `MeshStandardMaterial::opacity` | 部分 | native material data |
| `Material.transparent` | `scene.rs` / `MeshStandardMaterial::transparent` | 部分 | native material data |
| `Material.alphaHash` | `materials.rs` / `MaterialOptions::alpha_hash` | 部分 | typed state; backend execution not claimed |
| `Material.blendSrc` | `materials.rs` / `MaterialOptions::blend_src` | 部分 | typed state; backend execution not claimed |
| `Material.blendDst` | `materials.rs` / `MaterialOptions::blend_dst` | 部分 | typed state; backend execution not claimed |
| `Material.blendEquation` | `materials.rs` / `MaterialOptions::blend_equation` | 部分 | typed state; backend execution not claimed |
| `Material.blendSrcAlpha` | `materials.rs` / `MaterialOptions::blend_src_alpha / blend_components / composite_rgba` | 部分 | actual reference CPU composition and JSON; no renderer integration |
| `Material.blendDstAlpha` | `materials.rs` / `MaterialOptions::blend_dst_alpha / blend_components / composite_rgba` | 部分 | actual reference CPU composition and JSON; no renderer integration |
| `Material.blendEquationAlpha` | `materials.rs` / `MaterialOptions::blend_equation_alpha / blend_components / composite_rgba` | 部分 | actual reference CPU composition and JSON; no renderer integration |
| `Material.blendColor` | `materials.rs` / `MaterialOptions::blend_color / blend_components / composite_rgba` | 部分 | actual reference CPU composition and JSON; no renderer integration |
| `Material.blendAlpha` | `materials.rs` / `MaterialOptions::blend_alpha / blend_components / composite_rgba` | 部分 | actual reference CPU composition and JSON; no renderer integration |
| `Material.depthFunc` | `materials.rs` / `MaterialOptions::depth_func` | 部分 | typed state; backend execution not claimed |
| `Material.depthTest` | `materials.rs` / `MaterialOptions::depth_test` | 部分 | typed state; backend execution not claimed |
| `Material.depthWrite` | `materials.rs` / `MaterialOptions::depth_write` | 部分 | typed state; backend execution not claimed |
| `Material.stencilWriteMask` | `materials.rs` / `MaterialOptions::stencil_write_mask` | 部分 | typed state; backend execution not claimed |
| `Material.stencilFunc` | `materials.rs` / `MaterialOptions::stencil_func` | 部分 | typed state; backend execution not claimed |
| `Material.stencilRef` | `materials.rs` / `MaterialOptions::stencil_ref` | 部分 | typed state; backend execution not claimed |
| `Material.stencilFuncMask` | `materials.rs` / `MaterialOptions::stencil_func_mask` | 部分 | typed state; backend execution not claimed |
| `Material.stencilFail` | `materials.rs` / `MaterialOptions::stencil_fail` | 部分 | typed state; backend execution not claimed |
| `Material.stencilZFail` | `materials.rs` / `MaterialOptions::stencil_z_fail` | 部分 | typed state; backend execution not claimed |
| `Material.stencilZPass` | `materials.rs` / `MaterialOptions::stencil_z_pass` | 部分 | typed state; backend execution not claimed |
| `Material.stencilWrite` | `materials.rs` / `MaterialOptions::stencil_write` | 部分 | typed state; backend execution not claimed |
| `Material.clippingPlanes` | `materials.rs` / `MaterialOptions::clipping_planes` | 部分 | typed state; backend execution not claimed |
| `Material.clipIntersection` | `materials.rs` / `MaterialOptions::clip_intersection` | 部分 | typed state; backend execution not claimed |
| `Material.clipShadows` | `materials.rs` / `MaterialOptions::clip_shadows` | 部分 | typed state; backend execution not claimed |
| `Material.shadowSide` | `materials.rs / loaders.rs / three_json_records.rs` / `MaterialOptions::shadow_side / MeshStandardMaterial::effective_shadow_side` | 部分 | explicit side/null, r188 VSM vs other shadow-map side policy, JSON; no GPU shadow rendering |
| `Material.colorWrite` | `materials.rs` / `MaterialOptions::color_write` | 部分 | typed state; backend execution not claimed |
| `Material.precision` | `materials.rs / loaders.rs / three_json_records.rs` / `ShaderPrecision / MaterialOptions::effective_precision` | 部分 | typed native default/override and explicit JSON extension; r188 does not persist precision by default; hardware/compiler deferred |
| `Material.polygonOffset` | `materials.rs` / `MaterialOptions::polygon_offset` | 部分 | typed state; backend execution not claimed |
| `Material.polygonOffsetFactor` | `materials.rs` / `MaterialOptions::polygon_offset_factor` | 部分 | typed state; backend execution not claimed |
| `Material.polygonOffsetUnits` | `materials.rs` / `MaterialOptions::polygon_offset_units` | 部分 | typed state; backend execution not claimed |
| `Material.dithering` | `materials.rs` / `MaterialOptions::dithering` | 部分 | typed state; backend execution not claimed |
| `Material.alphaToCoverage` | `materials.rs / loaders.rs / three_json_records.rs` / `MaterialOptions::alpha_to_coverage / effective_shadow_alpha_test` | 部分 | actual typed flag + r188 shadow cutoff approximation and JSON; no actual MSAA/coverage |
| `Material.premultipliedAlpha` | `materials.rs` / `MaterialOptions::premultiplied_alpha` | 部分 | typed state; backend execution not claimed |
| `Material.forceSinglePass` | `materials.rs / loaders.rs / three_json_records.rs` / `MaterialOptions::force_single_pass / MeshStandardMaterial::draw_side_plan` | 部分 | transparent double-sided back/front plan or one pass; actual renderer deferred |
| `Material.allowOverride` | `materials.rs / loaders.rs / three_json_records.rs` / `MaterialOptions::allow_override / MeshStandardMaterial::effective_scene_material` | 已实现 | actual native override choice and JSON; renderer invocation not claimed |
| `Material.visible` | `materials.rs` / `MaterialOptions::visible` | 部分 | typed state; backend execution not claimed |
| `Material.toneMapped` | `materials.rs` / `MaterialOptions::tone_mapped` | 部分 | typed state; backend execution not claimed |
| `Material.userData` | `materials.rs / loaders.rs / three_json_records.rs` / `MaterialUserValue / MaterialOptions::set_user_data` | 已实现 | bounded recursive JSON null/bool/finite number/string/array/object, static record parse/export |
| `Material.version` | `materials.rs` / `MaterialOptions::version / mark_needs_update` | 已实现 | checked transient material revision; not serialized, no GPU cache |

### Materials.js
未审：barrel/export/间接声明需核对。

### [MeshBasicMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshBasicMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshBasicMaterial.constructor` | `materials.rs` / `MeshBasicMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshBasicMaterial.copy` | `materials.rs` / `MeshBasicMaterial::Clone` | 部分 | native clone |
| `MeshBasicMaterial.isMeshBasicMaterial` | `materials.rs` / `MeshBasicMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshBasicMaterial.type` | `materials.rs` / `MeshBasicMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshBasicMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `MeshBasicMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshBasicMaterial.lightMap` | `materials.rs` / `MaterialTextures::light_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshBasicMaterial.lightMapIntensity` | `scene.rs` / `MeshStandardMaterial::light_map_intensity` | 部分 | native material storage |
| `MeshBasicMaterial.aoMap` | `materials.rs` / `MaterialTextures::ao_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshBasicMaterial.aoMapIntensity` | `scene.rs` / `MeshStandardMaterial::ao_map_intensity` | 部分 | native material storage |
| `MeshBasicMaterial.specularMap` | `materials.rs` / `MaterialTextures::specular_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshBasicMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshBasicMaterial.envMap` | `materials.rs` / `MaterialTextures::env_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshBasicMaterial.envMapRotation` | `scene.rs` / `MeshStandardMaterial::env_map_rotation` | 部分 | native material storage |
| `MeshBasicMaterial.combine` | `materials.rs` / `PhysicalParameters::reflectivity / native environment state` | 本地专项 | legacy env combine/refraction not represented for these models; local environment roughness pipeline and exact shading |
| `MeshBasicMaterial.reflectivity` | `materials.rs` / `PhysicalParameters::reflectivity / native environment state` | 本地专项 | legacy env combine/refraction not represented for these models; local environment roughness pipeline and exact shading |
| `MeshBasicMaterial.refractionRatio` | `materials.rs` / `PhysicalParameters::reflectivity / native environment state` | 本地专项 | legacy env combine/refraction not represented for these models; local environment roughness pipeline and exact shading |
| `MeshBasicMaterial.wireframe` | `materials.rs` / `MaterialOptions::wireframe` | 部分 | native state |
| `MeshBasicMaterial.wireframeLinewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | native state |
| `MeshBasicMaterial.wireframeLinecap` | `materials.rs` / `MaterialOptions::wireframe_linecap` | 部分 | native state |
| `MeshBasicMaterial.wireframeLinejoin` | `materials.rs` / `MaterialOptions::wireframe_linejoin` | 部分 | native state |
| `MeshBasicMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

### [MeshDepthMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshDepthMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshDepthMaterial.constructor` | `materials.rs` / `MeshDepthMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshDepthMaterial.copy` | `materials.rs` / `MeshDepthMaterial::Clone` | 部分 | native clone |
| `MeshDepthMaterial.isMeshDepthMaterial` | `materials.rs` / `MeshDepthMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshDepthMaterial.type` | `materials.rs` / `MeshDepthMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshDepthMaterial.depthPacking` | `materials.rs` / `MaterialModel::Depth` | 部分 | typed model |
| `MeshDepthMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshDepthMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshDepthMaterial.displacementMap` | `materials.rs` / `MaterialTextures::displacement_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshDepthMaterial.displacementScale` | `scene.rs` / `MeshStandardMaterial::displacement_scale` | 部分 | native material storage |
| `MeshDepthMaterial.displacementBias` | `scene.rs` / `MeshStandardMaterial::displacement_bias` | 部分 | native material storage |
| `MeshDepthMaterial.wireframe` | `materials.rs` / `MaterialOptions::wireframe` | 部分 | native state |
| `MeshDepthMaterial.wireframeLinewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | native state |

### [MeshDistanceMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshDistanceMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshDistanceMaterial.constructor` | `materials.rs` / `MeshDistanceMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshDistanceMaterial.copy` | `materials.rs` / `MeshDistanceMaterial::Clone` | 部分 | native clone |
| `MeshDistanceMaterial.isMeshDistanceMaterial` | `materials.rs` / `MeshDistanceMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshDistanceMaterial.type` | `materials.rs` / `MeshDistanceMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshDistanceMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshDistanceMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshDistanceMaterial.displacementMap` | `materials.rs` / `MaterialTextures::displacement_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshDistanceMaterial.displacementScale` | `scene.rs` / `MeshStandardMaterial::displacement_scale` | 部分 | native material storage |
| `MeshDistanceMaterial.displacementBias` | `scene.rs` / `MeshStandardMaterial::displacement_bias` | 部分 | native material storage |

### [MeshLambertMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshLambertMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshLambertMaterial.constructor` | `materials.rs` / `MeshLambertMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshLambertMaterial.copy` | `materials.rs` / `MeshLambertMaterial::Clone` | 部分 | native clone |
| `MeshLambertMaterial.isMeshLambertMaterial` | `materials.rs` / `MeshLambertMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshLambertMaterial.type` | `materials.rs` / `MeshLambertMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshLambertMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `MeshLambertMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.lightMap` | `materials.rs` / `MaterialTextures::light_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.lightMapIntensity` | `scene.rs` / `MeshStandardMaterial::light_map_intensity` | 部分 | native material storage |
| `MeshLambertMaterial.aoMap` | `materials.rs` / `MaterialTextures::ao_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.aoMapIntensity` | `scene.rs` / `MeshStandardMaterial::ao_map_intensity` | 部分 | native material storage |
| `MeshLambertMaterial.emissive` | `scene.rs` / `MeshStandardMaterial::emissive` | 部分 | native material storage |
| `MeshLambertMaterial.emissiveIntensity` | `scene.rs` / `MeshStandardMaterial::emissive_intensity` | 部分 | native material storage |
| `MeshLambertMaterial.emissiveMap` | `materials.rs` / `MaterialTextures::emissive_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.bumpMap` | `materials.rs` / `MaterialTextures::bump_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.bumpScale` | `scene.rs` / `MeshStandardMaterial::bump_scale` | 部分 | native material storage |
| `MeshLambertMaterial.normalMap` | `materials.rs` / `MaterialTextures::normal_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.normalMapType` | `scene.rs` / `MeshStandardMaterial::normal_map_type` | 部分 | native material storage |
| `MeshLambertMaterial.normalScale` | `scene.rs` / `MeshStandardMaterial::normal_scale` | 部分 | native material storage |
| `MeshLambertMaterial.displacementMap` | `materials.rs` / `MaterialTextures::displacement_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.displacementScale` | `scene.rs` / `MeshStandardMaterial::displacement_scale` | 部分 | native material storage |
| `MeshLambertMaterial.displacementBias` | `scene.rs` / `MeshStandardMaterial::displacement_bias` | 部分 | native material storage |
| `MeshLambertMaterial.specularMap` | `materials.rs` / `MaterialTextures::specular_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.envMap` | `materials.rs` / `MaterialTextures::env_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshLambertMaterial.envMapRotation` | `scene.rs` / `MeshStandardMaterial::env_map_rotation` | 部分 | native material storage |
| `MeshLambertMaterial.combine` | `materials.rs` / `PhysicalParameters::reflectivity / native environment state` | 本地专项 | legacy env combine/refraction not represented for these models; local environment roughness pipeline and exact shading |
| `MeshLambertMaterial.reflectivity` | `materials.rs` / `PhysicalParameters::reflectivity / native environment state` | 本地专项 | legacy env combine/refraction not represented for these models; local environment roughness pipeline and exact shading |
| `MeshLambertMaterial.envMapIntensity` | `scene.rs` / `MeshStandardMaterial::env_map_intensity` | 部分 | native material storage |
| `MeshLambertMaterial.refractionRatio` | `materials.rs` / `PhysicalParameters::reflectivity / native environment state` | 本地专项 | legacy env combine/refraction not represented for these models; local environment roughness pipeline and exact shading |
| `MeshLambertMaterial.wireframe` | `materials.rs` / `MaterialOptions::wireframe` | 部分 | native state |
| `MeshLambertMaterial.wireframeLinewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | native state |
| `MeshLambertMaterial.wireframeLinecap` | `materials.rs` / `MaterialOptions::wireframe_linecap` | 部分 | native state |
| `MeshLambertMaterial.wireframeLinejoin` | `materials.rs` / `MaterialOptions::wireframe_linejoin` | 部分 | native state |
| `MeshLambertMaterial.flatShading` | `scene.rs` / `MeshStandardMaterial::flat_shading` | 部分 | native material storage |
| `MeshLambertMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

### [MeshMatcapMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshMatcapMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshMatcapMaterial.constructor` | `materials.rs` / `MeshMatcapMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshMatcapMaterial.copy` | `materials.rs` / `MeshMatcapMaterial::Clone` | 部分 | native clone |
| `MeshMatcapMaterial.isMeshMatcapMaterial` | `materials.rs` / `MeshMatcapMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshMatcapMaterial.defines` | `—` / `—` | 后续门控 | renderer material defines not yet executed |
| `MeshMatcapMaterial.type` | `materials.rs` / `MeshMatcapMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshMatcapMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `MeshMatcapMaterial.matcap` | `materials.rs` / `MaterialTextures::matcap` | 部分 | Arc native texture description; backend sampling varies |
| `MeshMatcapMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshMatcapMaterial.bumpMap` | `materials.rs` / `MaterialTextures::bump_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshMatcapMaterial.bumpScale` | `scene.rs` / `MeshStandardMaterial::bump_scale` | 部分 | native material storage |
| `MeshMatcapMaterial.normalMap` | `materials.rs` / `MaterialTextures::normal_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshMatcapMaterial.normalMapType` | `scene.rs` / `MeshStandardMaterial::normal_map_type` | 部分 | native material storage |
| `MeshMatcapMaterial.normalScale` | `scene.rs` / `MeshStandardMaterial::normal_scale` | 部分 | native material storage |
| `MeshMatcapMaterial.displacementMap` | `materials.rs` / `MaterialTextures::displacement_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshMatcapMaterial.displacementScale` | `scene.rs` / `MeshStandardMaterial::displacement_scale` | 部分 | native material storage |
| `MeshMatcapMaterial.displacementBias` | `scene.rs` / `MeshStandardMaterial::displacement_bias` | 部分 | native material storage |
| `MeshMatcapMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshMatcapMaterial.wireframe` | `materials.rs` / `MaterialOptions::wireframe` | 部分 | native state |
| `MeshMatcapMaterial.wireframeLinewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | native state |
| `MeshMatcapMaterial.flatShading` | `scene.rs` / `MeshStandardMaterial::flat_shading` | 部分 | native material storage |
| `MeshMatcapMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

### [MeshNormalMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshNormalMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshNormalMaterial.constructor` | `materials.rs` / `MeshNormalMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshNormalMaterial.copy` | `materials.rs` / `MeshNormalMaterial::Clone` | 部分 | native clone |
| `MeshNormalMaterial.isMeshNormalMaterial` | `materials.rs` / `MeshNormalMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshNormalMaterial.type` | `materials.rs` / `MeshNormalMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshNormalMaterial.bumpMap` | `materials.rs` / `MaterialTextures::bump_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshNormalMaterial.bumpScale` | `scene.rs` / `MeshStandardMaterial::bump_scale` | 部分 | native material storage |
| `MeshNormalMaterial.normalMap` | `materials.rs` / `MaterialTextures::normal_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshNormalMaterial.normalMapType` | `scene.rs` / `MeshStandardMaterial::normal_map_type` | 部分 | native material storage |
| `MeshNormalMaterial.normalScale` | `scene.rs` / `MeshStandardMaterial::normal_scale` | 部分 | native material storage |
| `MeshNormalMaterial.displacementMap` | `materials.rs` / `MaterialTextures::displacement_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshNormalMaterial.displacementScale` | `scene.rs` / `MeshStandardMaterial::displacement_scale` | 部分 | native material storage |
| `MeshNormalMaterial.displacementBias` | `scene.rs` / `MeshStandardMaterial::displacement_bias` | 部分 | native material storage |
| `MeshNormalMaterial.wireframe` | `materials.rs` / `MaterialOptions::wireframe` | 部分 | native state |
| `MeshNormalMaterial.wireframeLinewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | native state |
| `MeshNormalMaterial.flatShading` | `scene.rs` / `MeshStandardMaterial::flat_shading` | 部分 | native material storage |

### [MeshPhongMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshPhongMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshPhongMaterial.constructor` | `materials.rs` / `MeshPhongMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshPhongMaterial.copy` | `materials.rs` / `MeshPhongMaterial::Clone` | 部分 | native clone |
| `MeshPhongMaterial.isMeshPhongMaterial` | `materials.rs` / `MeshPhongMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshPhongMaterial.type` | `materials.rs` / `MeshPhongMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshPhongMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `MeshPhongMaterial.specular` | `materials.rs` / `MaterialModel::Phong` | 部分 | typed model |
| `MeshPhongMaterial.shininess` | `materials.rs` / `MaterialModel::Phong` | 部分 | typed model |
| `MeshPhongMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.lightMap` | `materials.rs` / `MaterialTextures::light_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.lightMapIntensity` | `scene.rs` / `MeshStandardMaterial::light_map_intensity` | 部分 | native material storage |
| `MeshPhongMaterial.aoMap` | `materials.rs` / `MaterialTextures::ao_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.aoMapIntensity` | `scene.rs` / `MeshStandardMaterial::ao_map_intensity` | 部分 | native material storage |
| `MeshPhongMaterial.emissive` | `scene.rs` / `MeshStandardMaterial::emissive` | 部分 | native material storage |
| `MeshPhongMaterial.emissiveIntensity` | `scene.rs` / `MeshStandardMaterial::emissive_intensity` | 部分 | native material storage |
| `MeshPhongMaterial.emissiveMap` | `materials.rs` / `MaterialTextures::emissive_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.bumpMap` | `materials.rs` / `MaterialTextures::bump_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.bumpScale` | `scene.rs` / `MeshStandardMaterial::bump_scale` | 部分 | native material storage |
| `MeshPhongMaterial.normalMap` | `materials.rs` / `MaterialTextures::normal_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.normalMapType` | `scene.rs` / `MeshStandardMaterial::normal_map_type` | 部分 | native material storage |
| `MeshPhongMaterial.normalScale` | `scene.rs` / `MeshStandardMaterial::normal_scale` | 部分 | native material storage |
| `MeshPhongMaterial.displacementMap` | `materials.rs` / `MaterialTextures::displacement_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.displacementScale` | `scene.rs` / `MeshStandardMaterial::displacement_scale` | 部分 | native material storage |
| `MeshPhongMaterial.displacementBias` | `scene.rs` / `MeshStandardMaterial::displacement_bias` | 部分 | native material storage |
| `MeshPhongMaterial.specularMap` | `materials.rs` / `MaterialTextures::specular_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.envMap` | `materials.rs` / `MaterialTextures::env_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhongMaterial.envMapRotation` | `scene.rs` / `MeshStandardMaterial::env_map_rotation` | 部分 | native material storage |
| `MeshPhongMaterial.combine` | `materials.rs` / `PhysicalParameters::reflectivity / native environment state` | 本地专项 | legacy env combine/refraction not represented for these models; local environment roughness pipeline and exact shading |
| `MeshPhongMaterial.reflectivity` | `materials.rs` / `PhysicalParameters::reflectivity / native environment state` | 本地专项 | legacy env combine/refraction not represented for these models; local environment roughness pipeline and exact shading |
| `MeshPhongMaterial.envMapIntensity` | `scene.rs` / `MeshStandardMaterial::env_map_intensity` | 部分 | native material storage |
| `MeshPhongMaterial.refractionRatio` | `materials.rs` / `PhysicalParameters::reflectivity / native environment state` | 本地专项 | legacy env combine/refraction not represented for these models; local environment roughness pipeline and exact shading |
| `MeshPhongMaterial.wireframe` | `materials.rs` / `MaterialOptions::wireframe` | 部分 | native state |
| `MeshPhongMaterial.wireframeLinewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | native state |
| `MeshPhongMaterial.wireframeLinecap` | `materials.rs` / `MaterialOptions::wireframe_linecap` | 部分 | native state |
| `MeshPhongMaterial.wireframeLinejoin` | `materials.rs` / `MaterialOptions::wireframe_linejoin` | 部分 | native state |
| `MeshPhongMaterial.flatShading` | `scene.rs` / `MeshStandardMaterial::flat_shading` | 部分 | native material storage |
| `MeshPhongMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

### [MeshPhysicalMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshPhysicalMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshPhysicalMaterial.constructor` | `scene.rs` / `MeshPhysicalMaterial::default` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshPhysicalMaterial.anisotropy` | `materials.rs` / `PhysicalParameters::anisotropy` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.clearcoat` | `scene.rs` / `MeshStandardMaterial::clearcoat` | 部分 | native physical values |
| `MeshPhysicalMaterial.diffuseRoughness` | `materials.rs` / `PhysicalParameters::diffuse_roughness` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.iridescence` | `materials.rs` / `PhysicalParameters::iridescence` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.dispersion` | `materials.rs` / `PhysicalParameters::dispersion` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.reflectivity` | `materials.rs` / `PhysicalParameters::reflectivity / set_reflectivity` | 部分 | dielectric IOR conversion |
| `MeshPhysicalMaterial.retroreflectivity` | `materials.rs` / `PhysicalParameters::retroreflectivity` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.sheen` | `materials.rs` / `PhysicalParameters::sheen` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.transmission` | `materials.rs` / `PhysicalParameters::transmission` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.iridescenceThicknessRange` | `materials.rs` / `PhysicalParameters` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.copy` | `scene.rs` / `MeshPhysicalMaterial::Clone` | 部分 | native clone |
| `MeshPhysicalMaterial.isMeshPhysicalMaterial` | `scene.rs` / `MeshPhysicalMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshPhysicalMaterial.defines` | `—` / `—` | 后续门控 | renderer material defines not yet executed |
| `MeshPhysicalMaterial.type` | `scene.rs` / `MeshPhysicalMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshPhysicalMaterial.anisotropyRotation` | `materials.rs` / `PhysicalParameters::anisotropy_rotation` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.anisotropyMap` | `materials.rs` / `MaterialTextures::anisotropy_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.clearcoatMap` | `materials.rs` / `MaterialTextures::clearcoat_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.clearcoatRoughness` | `scene.rs` / `MeshStandardMaterial::clearcoat_roughness` | 部分 | native physical values |
| `MeshPhysicalMaterial.clearcoatRoughnessMap` | `materials.rs` / `MaterialTextures::clearcoat_roughness_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.clearcoatNormalScale` | `scene.rs` / `MeshStandardMaterial::clearcoat_normal_scale` | 部分 | native material storage |
| `MeshPhysicalMaterial.clearcoatNormalMap` | `materials.rs` / `MaterialTextures::clearcoat_normal_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.diffuseRoughnessMap` | `materials.rs` / `MaterialTextures::diffuse_roughness_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.ior` | `materials.rs` / `PhysicalParameters::ior` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.iridescenceMap` | `materials.rs` / `MaterialTextures::iridescence_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.iridescenceIOR` | `materials.rs` / `PhysicalParameters::iridescence_ior` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.iridescenceThicknessMinimum` | `materials.rs` / `PhysicalParameters` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.iridescenceThicknessMaximum` | `materials.rs` / `PhysicalParameters` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.iridescenceThicknessMap` | `materials.rs` / `MaterialTextures::iridescence_thickness_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.sheenColor` | `materials.rs` / `PhysicalParameters::sheen_color` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.sheenColorMap` | `materials.rs` / `MaterialTextures::sheen_color_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.sheenRoughness` | `materials.rs` / `PhysicalParameters::sheen_roughness` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.sheenRoughnessMap` | `materials.rs` / `MaterialTextures::sheen_roughness_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.transmissionMap` | `materials.rs` / `MaterialTextures::transmission_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.thickness` | `materials.rs` / `PhysicalParameters::thickness` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.thicknessMap` | `materials.rs` / `MaterialTextures::thickness_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.attenuationDistance` | `materials.rs` / `PhysicalParameters::attenuation_distance` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.attenuationColor` | `materials.rs` / `PhysicalParameters::attenuation_color` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.specularIntensity` | `materials.rs` / `PhysicalParameters::specular_intensity` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.specularIntensityMap` | `materials.rs` / `MaterialTextures::specular_intensity_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshPhysicalMaterial.specularColor` | `materials.rs` / `PhysicalParameters::specular_color` | 部分 | typed scalar/color; rendering parity unverified |
| `MeshPhysicalMaterial.specularColorMap` | `materials.rs` / `MaterialTextures::specular_color_map` | 部分 | Arc native texture description; backend sampling varies |

### [MeshStandardMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshStandardMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshStandardMaterial.constructor` | `scene.rs` / `MeshStandardMaterial::default` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshStandardMaterial.copy` | `scene.rs` / `MeshStandardMaterial::Clone` | 部分 | native clone |
| `MeshStandardMaterial.isMeshStandardMaterial` | `scene.rs` / `MeshStandardMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshStandardMaterial.type` | `scene.rs` / `MeshStandardMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshStandardMaterial.defines` | `—` / `—` | 后续门控 | renderer material defines not yet executed |
| `MeshStandardMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `MeshStandardMaterial.roughness` | `scene.rs` / `MeshStandardMaterial::roughness` | 部分 | native material storage |
| `MeshStandardMaterial.metalness` | `scene.rs` / `MeshStandardMaterial::metalness` | 部分 | native material storage |
| `MeshStandardMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.lightMap` | `materials.rs` / `MaterialTextures::light_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.lightMapIntensity` | `scene.rs` / `MeshStandardMaterial::light_map_intensity` | 部分 | native material storage |
| `MeshStandardMaterial.aoMap` | `materials.rs` / `MaterialTextures::ao_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.aoMapIntensity` | `scene.rs` / `MeshStandardMaterial::ao_map_intensity` | 部分 | native material storage |
| `MeshStandardMaterial.emissive` | `scene.rs` / `MeshStandardMaterial::emissive` | 部分 | native material storage |
| `MeshStandardMaterial.emissiveIntensity` | `scene.rs` / `MeshStandardMaterial::emissive_intensity` | 部分 | native material storage |
| `MeshStandardMaterial.emissiveMap` | `materials.rs` / `MaterialTextures::emissive_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.bumpMap` | `materials.rs` / `MaterialTextures::bump_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.bumpScale` | `scene.rs` / `MeshStandardMaterial::bump_scale` | 部分 | native material storage |
| `MeshStandardMaterial.normalMap` | `materials.rs` / `MaterialTextures::normal_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.normalMapType` | `scene.rs` / `MeshStandardMaterial::normal_map_type` | 部分 | native material storage |
| `MeshStandardMaterial.normalScale` | `scene.rs` / `MeshStandardMaterial::normal_scale` | 部分 | native material storage |
| `MeshStandardMaterial.displacementMap` | `materials.rs` / `MaterialTextures::displacement_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.displacementScale` | `scene.rs` / `MeshStandardMaterial::displacement_scale` | 部分 | native material storage |
| `MeshStandardMaterial.displacementBias` | `scene.rs` / `MeshStandardMaterial::displacement_bias` | 部分 | native material storage |
| `MeshStandardMaterial.roughnessMap` | `materials.rs` / `MaterialTextures::roughness_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.metalnessMap` | `materials.rs` / `MaterialTextures::metalness_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.envMap` | `materials.rs` / `MaterialTextures::env_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshStandardMaterial.envMapRotation` | `scene.rs` / `MeshStandardMaterial::env_map_rotation` | 部分 | native material storage |
| `MeshStandardMaterial.envMapIntensity` | `scene.rs` / `MeshStandardMaterial::env_map_intensity` | 部分 | native material storage |
| `MeshStandardMaterial.wireframe` | `materials.rs` / `MaterialOptions::wireframe` | 部分 | native state |
| `MeshStandardMaterial.wireframeLinewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | native state |
| `MeshStandardMaterial.wireframeLinecap` | `materials.rs` / `MaterialOptions::wireframe_linecap` | 部分 | native state |
| `MeshStandardMaterial.wireframeLinejoin` | `materials.rs` / `MaterialOptions::wireframe_linejoin` | 部分 | native state |
| `MeshStandardMaterial.flatShading` | `scene.rs` / `MeshStandardMaterial::flat_shading` | 部分 | native material storage |
| `MeshStandardMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

### [MeshToonMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/MeshToonMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `MeshToonMaterial.constructor` | `materials.rs` / `MeshToonMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `MeshToonMaterial.copy` | `materials.rs` / `MeshToonMaterial::Clone` | 部分 | native clone |
| `MeshToonMaterial.isMeshToonMaterial` | `materials.rs` / `MeshToonMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshToonMaterial.defines` | `—` / `—` | 后续门控 | renderer material defines not yet executed |
| `MeshToonMaterial.type` | `materials.rs` / `MeshToonMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `MeshToonMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `MeshToonMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshToonMaterial.gradientMap` | `materials.rs` / `MaterialTextures::gradient_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshToonMaterial.lightMap` | `materials.rs` / `MaterialTextures::light_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshToonMaterial.lightMapIntensity` | `scene.rs` / `MeshStandardMaterial::light_map_intensity` | 部分 | native material storage |
| `MeshToonMaterial.aoMap` | `materials.rs` / `MaterialTextures::ao_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshToonMaterial.aoMapIntensity` | `scene.rs` / `MeshStandardMaterial::ao_map_intensity` | 部分 | native material storage |
| `MeshToonMaterial.emissive` | `scene.rs` / `MeshStandardMaterial::emissive` | 部分 | native material storage |
| `MeshToonMaterial.emissiveIntensity` | `scene.rs` / `MeshStandardMaterial::emissive_intensity` | 部分 | native material storage |
| `MeshToonMaterial.emissiveMap` | `materials.rs` / `MaterialTextures::emissive_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshToonMaterial.bumpMap` | `materials.rs` / `MaterialTextures::bump_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshToonMaterial.bumpScale` | `scene.rs` / `MeshStandardMaterial::bump_scale` | 部分 | native material storage |
| `MeshToonMaterial.normalMap` | `materials.rs` / `MaterialTextures::normal_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshToonMaterial.normalMapType` | `scene.rs` / `MeshStandardMaterial::normal_map_type` | 部分 | native material storage |
| `MeshToonMaterial.normalScale` | `scene.rs` / `MeshStandardMaterial::normal_scale` | 部分 | native material storage |
| `MeshToonMaterial.displacementMap` | `materials.rs` / `MaterialTextures::displacement_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshToonMaterial.displacementScale` | `scene.rs` / `MeshStandardMaterial::displacement_scale` | 部分 | native material storage |
| `MeshToonMaterial.displacementBias` | `scene.rs` / `MeshStandardMaterial::displacement_bias` | 部分 | native material storage |
| `MeshToonMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `MeshToonMaterial.wireframe` | `materials.rs` / `MaterialOptions::wireframe` | 部分 | native state |
| `MeshToonMaterial.wireframeLinewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | native state |
| `MeshToonMaterial.wireframeLinecap` | `materials.rs` / `MaterialOptions::wireframe_linecap` | 部分 | native state |
| `MeshToonMaterial.wireframeLinejoin` | `materials.rs` / `MaterialOptions::wireframe_linejoin` | 部分 | native state |
| `MeshToonMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

### [PointsMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/PointsMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `PointsMaterial.constructor` | `materials.rs` / `PointsMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `PointsMaterial.copy` | `materials.rs` / `PointsMaterial::Clone` | 部分 | native clone |
| `PointsMaterial.isPointsMaterial` | `materials.rs` / `PointsMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `PointsMaterial.type` | `materials.rs` / `PointsMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `PointsMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `PointsMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `PointsMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `PointsMaterial.size` | `materials.rs` / `MaterialModel::Points` | 部分 | typed model |
| `PointsMaterial.sizeAttenuation` | `materials.rs` / `MaterialModel::Points` | 部分 | typed model |
| `PointsMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

### [RawShaderMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/RawShaderMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `RawShaderMaterial.constructor` | `materials.rs` / `RawShaderMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `RawShaderMaterial.isRawShaderMaterial` | `materials.rs` / `RawShaderMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `RawShaderMaterial.type` | `materials.rs` / `RawShaderMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |

### [ShaderMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/ShaderMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `ShaderMaterial.constructor` | `materials.rs` / `ShaderMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `ShaderMaterial.copy` | `materials.rs` / `ShaderParameters::clone_cpu` | 部分 | actual independent typed map/group copies; no renderer bindings |
| `ShaderMaterial.toJSON` | `three_json_records.rs` / `shader_record / material_record` | 部分 | opaque shader source, defines, CPU uniform typed values; texture resource tables excluded; no execution |
| `ShaderMaterial.fromJSON` | `loaders.rs` / `MaterialLoader::parse` | 部分 | bounded native typed values and source loading; shader execution and arbitrary JS extensions not supported |
| `ShaderMaterial.isShaderMaterial` | `materials.rs` / `ShaderMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `ShaderMaterial.type` | `materials.rs` / `ShaderMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `ShaderMaterial.defines` | `materials.rs` / `ShaderParameters::defines` | 部分 | descriptions only; shader execution staged |
| `ShaderMaterial.uniforms` | `materials.rs` / `ShaderParameters::uniforms` | 部分 | descriptions only; shader execution staged |
| `ShaderMaterial.uniformsGroups` | `materials.rs` / `ShaderParameters::uniforms_groups / add_uniform_group / remove_uniform_group` | 部分 | actual typed CPU groups, no GPU buffer bindings |
| `ShaderMaterial.vertexShader` | `materials.rs` / `ShaderParameters::vertex_shader` | 部分 | descriptions only; shader execution staged |
| `ShaderMaterial.fragmentShader` | `materials.rs` / `ShaderParameters::fragment_shader` | 部分 | descriptions only; shader execution staged |
| `ShaderMaterial.linewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | wireframe width data; shader line width absent |
| `ShaderMaterial.wireframe` | `materials.rs` / `MaterialOptions::wireframe` | 部分 | native state |
| `ShaderMaterial.wireframeLinewidth` | `materials.rs` / `MaterialOptions::wireframe_linewidth` | 部分 | native state |
| `ShaderMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |
| `ShaderMaterial.lights` | `materials.rs` / `ShaderParameters::lights` | 部分 | descriptions only; shader execution staged |
| `ShaderMaterial.clipping` | `materials.rs` / `ShaderParameters::clipping` | 部分 | descriptions only; shader execution staged |
| `ShaderMaterial.forceSinglePass` | `materials.rs` / `MaterialOptions::force_single_pass / MeshStandardMaterial::draw_side_plan` | 部分 | default true for Shader/RawShader as r188, CPU planning only |
| `ShaderMaterial.extensions` | `—` / `—` | 后续门控 | renderer pass control/WebGL extensions/attribute binding deferred |
| `ShaderMaterial.defaultAttributeValues` | `materials.rs` / `ShaderParameters::default_attribute_values / set_default_attribute_value / reset_default_attribute_values` | 已实现 | r188 defaults and bounded native descriptors, no shader backend |
| `ShaderMaterial.index0AttributeName` | `—` / `—` | 后续门控 | renderer pass control/WebGL extensions/attribute binding deferred |
| `ShaderMaterial.uniformsNeedUpdate` | `—` / `—` | 后续门控 | GPU uniform binding |
| `ShaderMaterial.glslVersion` | `materials.rs` / `ShaderParameters::glsl_version` | 部分 | descriptions only; shader execution staged |

### [ShadowMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/ShadowMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `ShadowMaterial.constructor` | `materials.rs` / `ShadowMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `ShadowMaterial.copy` | `materials.rs` / `ShadowMaterial::Clone` | 部分 | native clone |
| `ShadowMaterial.isShadowMaterial` | `materials.rs` / `ShadowMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `ShadowMaterial.type` | `materials.rs` / `ShadowMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `ShadowMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `ShadowMaterial.transparent` | `scene.rs` / `MeshStandardMaterial::transparent` | 部分 | native material storage |
| `ShadowMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

### [SpriteMaterial](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/materials/SpriteMaterial.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `SpriteMaterial.constructor` | `materials.rs` / `SpriteMaterial::new` | 部分 | native wrapper/payload; shader/render support varies |
| `SpriteMaterial.copy` | `materials.rs` / `SpriteMaterial::Clone` | 部分 | native clone |
| `SpriteMaterial.isSpriteMaterial` | `materials.rs` / `SpriteMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `SpriteMaterial.type` | `materials.rs` / `SpriteMaterial` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `SpriteMaterial.color` | `scene.rs` / `MeshStandardMaterial::color` | 部分 | native material storage |
| `SpriteMaterial.map` | `materials.rs` / `MaterialTextures::map` | 部分 | Arc native texture description; backend sampling varies |
| `SpriteMaterial.alphaMap` | `materials.rs` / `MaterialTextures::alpha_map` | 部分 | Arc native texture description; backend sampling varies |
| `SpriteMaterial.rotation` | `materials.rs` / `MaterialModel::Sprite` | 部分 | typed model |
| `SpriteMaterial.sizeAttenuation` | `materials.rs` / `MaterialModel::Sprite` | 部分 | typed model |
| `SpriteMaterial.transparent` | `scene.rs` / `MeshStandardMaterial::transparent` | 部分 | native material storage |
| `SpriteMaterial.fog` | `materials.rs` / `MaterialOptions::fog` | 部分 | native state |

## scenes

### [Fog](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes/Fog.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Fog.constructor` | `fog.rs` / `Fog::new` | 已实现 | 源码核对；本地运行待验 |
| `Fog.clone` | `fog.rs` / `Fog::Clone` | 部分 | native value clone |
| `Fog.toJSON` | `fog.rs` / `Fog::to_three_json` | 已实现 | 源码核对；本地运行待验 |
| `Fog.isFog` | `fog.rs` / `Fog` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Fog.name` | `fog.rs` / `Fog::to_three_json(name)` | 部分 | name 参数而非内存字段 |
| `Fog.color` | `fog.rs` / `Fog::color` | 已实现 | 源码核对；本地运行待验 |
| `Fog.near` | `fog.rs` / `Fog::near` | 已实现 | 源码核对；本地运行待验 |
| `Fog.far` | `fog.rs` / `Fog::far` | 已实现 | 源码核对；本地运行待验 |

### [FogExp2](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes/FogExp2.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `FogExp2.constructor` | `fog.rs` / `FogExp2::new` | 已实现 | 源码核对；本地运行待验 |
| `FogExp2.clone` | `fog.rs` / `FogExp2::Clone` | 部分 | native value clone |
| `FogExp2.toJSON` | `fog.rs` / `FogExp2::to_three_json` | 已实现 | 源码核对；本地运行待验 |
| `FogExp2.isFogExp2` | `fog.rs` / `FogExp2` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `FogExp2.name` | `fog.rs` / `FogExp2::to_three_json(name)` | 部分 | name 参数而非内存字段 |
| `FogExp2.color` | `fog.rs` / `FogExp2::color` | 已实现 | 源码核对；本地运行待验 |
| `FogExp2.density` | `fog.rs` / `FogExp2::density` | 已实现 | 源码核对；本地运行待验 |

### [Scene](https://github.com/mrdoob/three.js/blob/ef8cc6431ec0caea30aa9326dcf5d55d83f77391/src/scenes/Scene.js)

| r188 Symbol | Rust 文件 / 符号 | 状态 | 备注 |
|---|---|---|---|
| `Scene.constructor` | `scene.rs` / `Scene::new` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.copy` | `scene.rs` / `Scene::Clone` | 部分 | Rust owned clone |
| `Scene.toJSON` | `three_json.rs` / `static Scene writer` | 部分 | 静态对象子集 |
| `Scene.isScene` | `scene.rs` / `Scene` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Scene.type` | `scene.rs` / `Scene` | 部分 | native typed struct/enum identity; no JS type flag/string field |
| `Scene.background` | `scene.rs` / `Scene::background` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.environment` | `scene.rs` / `Scene::environment` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.fog` | `scene.rs` / `Scene::fog` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.backgroundBlurriness` | `scene.rs` / `Scene::background_blurriness` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.backgroundIntensity` | `scene.rs` / `Scene::background_intensity` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.backgroundRotation` | `scene.rs` / `Scene::background_rotation` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.environmentIntensity` | `scene.rs` / `Scene::environment_intensity` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.environmentRotation` | `scene.rs` / `Scene::environment_rotation` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.overrideMaterial` | `scene.rs` / `Scene::override_material` | 部分 | native owned scene；背景/color/texture 与环境数据已存，实际 PMREM/视觉属本地 |
| `Scene.matrixAutoUpdate` | `—` / `—` | 缺失 | native Scene container is not an Object3D; root transform can be an explicit Group |
